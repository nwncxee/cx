//! The table's graphics programs ([`cx_core::alloy::shader::program`]) built on a device: a program is asked for by number
//! ([`get`]), its texts are tried in turn ([`climb`]) and its modules stay here behind a [`Handle`] until it is freed. The
//! shim still fills their loose blocks and binds their images, so it reads what a program declares ([`with`]); the pipelines
//! are made by whoever draws, and one refused there sends the program on to its next text ([`next`]).
//!
//! **Thread:** the game's. **Locks:** none is held while a text is resolved or compiled.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::program::{self, DeviceOpts, Id, Key, Opts, ResolvedText};
use cx_core::graphics::vk::glsl::{GlslLooseOut, GlslProgramOut, glsl_translate_graphics, loose_block_align_bytes};
use cx_core::graphics::vk::spirv_exact;
use cx_host::platform::sync::SpinMutex;
use cx_vk::toolchain::shaderc::digest;
use cx_vk::types::{ShaderId, ShaderKind};

use super::build::{BuildError, Compiler, Module, stages};
use super::dispatch::Layout;
use super::slots::{self, Offered};
use super::source::{self as chain, HostLog, Lent, with_chain};
use crate::PASS_PROGRAMS;
use crate::device::PassDevice;

/// A program held here: its place in the low word, its serial in the high one, so a handle that outlived its program or its
/// device finds nothing. 0 is none.
pub type Handle = u64;

/// What a program does when its text does not build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fall {
    /// The override regions back to their stub first, for the rest of the module; then the shipped stages, said.
    World,
    /// The shipped stages, counted under `note`; `who` opens the line that says so.
    Said { who: &'static str, note: &'static str, to: &'static str },
    /// The shipped stages, unsaid: a leaner twin of a program that has said it.
    Silent,
    /// Nothing else to try.
    Never,
}

/// How a program is named and what follows its refusal.
struct Spec {
    /// Who the log says builds it.
    by: &'static str,
    label: String,
    fall: Fall,
}

const STAGE: &str = "the embedded stage";

fn spec(id: Id) -> Spec {
    let named = |label: &str, fall| Spec { by: "AlloyRenderer", label: label.into(), fall };
    let weather = |who, label| named(label, Fall::Said { who, note: label, to: STAGE });
    match id {
        Id::Halos => named("halos", Fall::Said { who: "halos'", note: "halos", to: STAGE }),
        Id::HighlightGlow => named("highlight glow", Fall::Never),
        Id::Beams => named("beams", Fall::Never),
        Id::Particles => named("particles", Fall::Never),
        Id::ParticleMotion => named("particle velocity", Fall::Never),
        Id::ParticleEffect => named("particle effects", Fall::Never),
        Id::Rain => weather("rain's", "rain"),
        Id::Snow => weather("snow's", "snow"),
        Id::RainMesh => weather("rain mesh's", "rain mesh"),
        Id::SnowMesh => weather("snow mesh's", "snow mesh"),
        Id::Splashes => weather("splash's", "splash"),
        Id::RainMotion => named("weather velocity", Fall::Never),
        Id::StormSky => named("vk storm sky", Fall::Said { who: "storm sky", note: "storm sky", to: "embedded" }),
        Id::StormBolts => named("vk storm bolts", Fall::Said { who: "storm bolt", note: "storm bolts", to: "embedded" }),
        Id::AirParticles => named("vk air particles", Fall::Never),
        Id::AirRibbons => named("vk air ribbons", Fall::Never),
        Id::AirDustUp => named("vk air dust up", Fall::Never),
        Id::FluidSplash => named("fluid splash", Fall::Never),
        Id::FluidUnderwater => named("fluid underwater", Fall::Never),
        Id::SpillMotion => named("spill velocity", Fall::Never),
        Id::LightmapBake => named("lightmap bake", Fall::Never),
        Id::IdView => named("id viz", Fall::Never),
        Id::CasterDepth => Spec { by: "CasterPass", ..named("caster layered depth", Fall::Never) },
        Id::CasterMasked => Spec { by: "CasterPass", ..named("caster layered masked depth", Fall::Never) },
        Id::LitDeferredNoSun | Id::LitDeferredNoSoft => named(&format!("{id:?}"), Fall::Silent),
        _ => named(&format!("{id:?}"), Fall::World),
    }
}

/// What an override that broke `id`'s own contract is counted under.
fn broken(id: Id) -> &'static str {
    match id {
        Id::Halos => "halos",
        Id::GrassBlade | Id::GrassBladeDepth | Id::GrassBladeMotion => "GrassField Vulkan Blades",
        _ => "GrassField Vulkan Cards",
    }
}

/// Where a program's texts come from.
pub trait Texts {
    /// Its stages now, or as they ship.
    fn text(&mut self, embedded: bool, log: &mut dyn Log) -> Result<ResolvedText, &'static str>;
    /// Whether override regions keep their stub.
    fn stubbed(&mut self) -> bool;
    fn stub(&mut self, on: bool);
}

/// The live chain's, opened for one text at a time.
struct Live(Key);

impl Texts for Live {
    fn text(&mut self, embedded: bool, log: &mut dyn Log) -> Result<ResolvedText, &'static str> {
        let sizes = chain::sizes();
        with_chain(false, |c| program::resolve(self.0, Opts { embedded, quiet: false, sizes: &sizes }, c, log))
    }

    fn stubbed(&mut self) -> bool {
        chain::stubbed()
    }

    fn stub(&mut self, on: bool) {
        chain::set_stub(on);
    }
}

/// Which texts a program was built from: as GL would compile them, and as Vulkan GLSL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prints {
    gl: [u8; 32],
    vk: [u8; 32],
}

fn gl_print(t: &ResolvedText) -> [u8; 32] {
    digest(&[&t.task, &t.vs, &t.geom, &t.fs])
}

fn vk_print(t: &GlslProgramOut) -> [u8; 32] {
    digest(&[&t.ts, &t.ms, &t.vs, &t.fs])
}

/// One text on its way to the device.
struct Text {
    prints: Prints,
    geom: String,
    vk: GlslProgramOut,
}

impl Text {
    fn of(key: Key, gl: Result<ResolvedText, &'static str>, device: DeviceOpts) -> Self {
        let (vk, gl) = match gl {
            Ok(t) => (program::translate(key, &t, device), t),
            Err(why) => (GlslProgramOut { error: Some(why.into()), ..Default::default() }, ResolvedText::default()),
        };
        Self { prints: Prints { gl: gl_print(&gl), vk: vk_print(&vk) }, geom: gl.geom, vk }
    }
}

/// A program as it is offered to the device.
pub struct Offer<'a> {
    pub label: &'a str,
    pub modules: &'a [Module],
    /// The text the modules are of.
    pub text: &'a GlslProgramOut,
}

/// How a program is asked for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask {
    /// The shipped stages alone.
    pub embedded: bool,
    /// Do not go back to the shipped stages when an override does not build.
    pub no_fallback: bool,
}

/// What [`climb`] ended with.
#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// The program held is of the same text, now of `Prints`.
    Kept(Prints),
    Made(Made),
    Nothing,
}

/// A program that was taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub label: String,
    prints: Prints,
    pub embedded: bool,
    declares: GlslProgramOut,
    layout: Layout,
    writes: u32,
}

/// [`View::writes`]: the reflection record.
pub const WRITES_REFLECTION: u32 = 1;
/// [`View::writes`]: the reactive mask.
pub const WRITES_REACTIVE: u32 = 2;
/// [`View::writes`]: the deferred foliage's layers.
pub const WRITES_FOLIAGE: u32 = 4;

/// Which of the optional attachments a pair's fragment stage writes. A blended lit stage carries the reflection outputs'
/// names and leaves the pair alone; a mesh program's stage is not asked.
fn writes(t: &GlslProgramOut) -> u32 {
    if !t.ts.is_empty() {
        return 0;
    }
    let has = |name: &str, bit| if t.fs.contains(name) { bit } else { 0 };
    let blended = t.fs.contains("#define CX_BLENDED_LIT");
    let refl = if blended { 0 } else { has("oReflN", WRITES_REFLECTION) };
    refl | has("fragReact", WRITES_REACTIVE) | has("oFolAlbedo", WRITES_FOLIAGE)
}

/// The block of the uniforms `loose` as `modules` lay it out, a whole number of vec4s: the fragment stage's, or the first
/// stage's where that keeps none.
pub fn laid_out(loose: &[GlslLooseOut], modules: &[Module]) -> Layout {
    let of = |k: ShaderKind| modules.iter().find(|m| m.0 == k).map(|m| Layout::of(loose, &m.1));
    let mut layout = of(ShaderKind::Fragment).unwrap_or_default();
    if layout.members.is_empty() {
        layout = of(ShaderKind::Vertex).or_else(|| of(ShaderKind::Task)).unwrap_or_default();
    }
    layout.bytes = loose_block_align_bytes(layout.bytes);
    layout
}

impl Made {
    fn of(label: &str, t: Text, modules: &[Module], embedded: bool) -> Self {
        let layout = laid_out(&t.vk.loose, modules);
        let writes = writes(&t.vk);
        let declares = GlslProgramOut { loose: t.vk.loose, opaques: t.vk.opaques, ..Default::default() };
        Self { label: label.into(), prints: t.prints, embedded, declares, layout, writes }
    }
}

/// What the log says of a text that did not build.
fn refusal(by: &str, label: &str, e: &BuildError) -> String {
    let (what, why) = match e {
        BuildError::Text(w) => ("translate", w),
        BuildError::Compile(w) => ("compile", w),
    };
    format!("{by}: the Vulkan {label} program did not {what} -- {why}")
}

/// Builds `t` and offers it; the program, when `take` took it. A text that does not build is said.
fn offer(
    s: &Spec,
    t: Text,
    embedded: bool,
    with: &dyn Compiler,
    take: &mut dyn FnMut(&Offer) -> bool,
    log: &mut dyn Log,
) -> Result<Made, Text> {
    match stages(&t.vk, &t.geom, &s.label, with) {
        Ok(m) if take(&Offer { label: &s.label, modules: &m, text: &t.vk }) => Ok(Made::of(&s.label, t, &m, embedded)),
        Ok(_) => Err(t),
        Err(e) => {
            log.always(&refusal(s.by, &s.label, &e));
            Err(t)
        }
    }
}

/// The modules of `gl`, one of program `key`'s texts. Any thread.
pub(super) fn build(
    key: Key,
    gl: ResolvedText,
    device: DeviceOpts,
    with: &dyn Compiler,
) -> Result<Vec<Module>, BuildError> {
    let t = Text::of(key, Ok(gl), device);
    stages(&t.vk, &t.geom, &spec(key.id).label, with)
}

/// Offers program `key`'s texts through `take` until one is taken: the chain's; for a world program that one with its override
/// regions back at their stub, which then stays for the module; the shipped one. A text that is the last one's again is
/// passed over. `held` is a program that may stand as it is, where the text is still its own. The names of the overrides
/// lost on the way come beside how it ended.
pub fn climb(
    key: Key,
    ask: Ask,
    held: Option<(Prints, bool)>,
    texts: &mut dyn Texts,
    device: DeviceOpts,
    with: &dyn Compiler,
    take: &mut dyn FnMut(&Offer) -> bool,
    log: &mut dyn Log,
) -> (End, Vec<String>) {
    let (s, mut lost) = (spec(key.id), Vec::new());
    let read = |embedded, texts: &mut dyn Texts, lost: &mut Vec<String>, log: &mut dyn Log| {
        let gl = texts.text(embedded, log);
        if gl.as_ref().is_ok_and(|t| t.fell_back) {
            lost.push(broken(key.id).into());
        }
        gl
    };
    let gl = read(ask.embedded, texts, &mut lost, log);
    let held = held.filter(|h| h.1 == ask.embedded).map(|h| h.0);
    if let (Some(h), Ok(t)) = (held, &gl)
        && h.gl == gl_print(t)
    {
        return (End::Kept(h), lost);
    }
    let first = Text::of(key, gl, device);
    if first.vk.error.is_none() && held.is_some_and(|h| h.vk == first.prints.vk) {
        return (End::Kept(first.prints), lost);
    }
    let tried = first.prints.vk;
    if let Ok(made) = offer(&s, first, ask.embedded, with, take, log) {
        return (End::Made(made), lost);
    }
    if ask.embedded {
        return (End::Nothing, lost);
    }
    if s.fall == Fall::World && !texts.stubbed() {
        texts.stub(true);
        let stub = read(false, texts, &mut lost, log);
        if stub.is_ok() {
            let stub = Text::of(key, stub, device);
            if stub.prints.vk != tried
                && let Ok(made) = offer(&s, stub, false, with, take, log)
            {
                log.always(&format!(
                    "AlloyRenderer: the server's inc_target.shd does not compile in Alloy's {} program -- Alloy's target \
                     shape draws until the module changes",
                    s.label
                ));
                return (End::Made(made), lost);
            }
        }
        texts.stub(false);
    }
    if ask.no_fallback {
        return (End::Nothing, lost);
    }
    let end = shipped(key, &s, tried, texts, device, with, take, &mut lost, log);
    (end, lost)
}

/// The last text of the ladder: the shipped one, when it is not the one `tried`.
#[allow(clippy::too_many_arguments)]
fn shipped(
    key: Key,
    s: &Spec,
    tried: [u8; 32],
    texts: &mut dyn Texts,
    device: DeviceOpts,
    with: &dyn Compiler,
    take: &mut dyn FnMut(&Offer) -> bool,
    lost: &mut Vec<String>,
    log: &mut dyn Log,
) -> End {
    if s.fall == Fall::Never {
        return End::Nothing;
    }
    let Ok(own) = texts.text(true, log) else { return End::Nothing };
    let own = Text::of(key, Ok(own), device);
    if own.prints.vk == tried {
        return End::Nothing;
    }
    let (who, note, to) = match s.fall {
        Fall::Said { who, note, to } => (who.into(), note.into(), to),
        _ => (format!("{}'s", s.label), s.label.clone(), STAGE),
    };
    if s.fall != Fall::Silent {
        log.always(&format!("AlloyRenderer: {who} shader override did not build (logged above) -- falling back to {to}"));
        lost.push(note);
    }
    offer(s, own, true, with, take, log).map_or(End::Nothing, End::Made)
}

/// The modules in the order [`View::shaders`] has them.
const KINDS: [ShaderKind; 5] =
    [ShaderKind::Vertex, ShaderKind::Fragment, ShaderKind::Task, ShaderKind::Mesh, ShaderKind::Geometry];

type Shaders = [ShaderId; KINDS.len()];

struct Held {
    serial: u32,
    /// `None` for one built of a text the shim gave ([`of_text`]).
    key: Option<Key>,
    shaders: Shaders,
    made: Made,
}

/// Every program on one device.
pub struct GraphicsState {
    device: usize,
    /// The last serial handed out; kept over a device change, so no handle of the old one matches.
    serial: u32,
    held: Vec<Option<Held>>,
}

impl GraphicsState {
    const fn new() -> Self {
        Self { device: 0, serial: 0, held: Vec::new() }
    }

    /// The device was destroyed, and every module with it.
    pub fn forget(&mut self, device: usize) {
        if self.device == device {
            self.device = 0;
            self.held.clear();
        }
    }

    fn at(&self, device: usize, h: Handle) -> Option<usize> {
        let (at, serial) = ((h & 0xffff_ffff) as usize, (h >> 32) as u32);
        let held = self.held.get(at)?.as_ref()?;
        (self.device == device && serial != 0 && held.serial == serial).then_some(at)
    }

    fn find(&self, device: usize, h: Handle) -> Option<&Held> {
        self.held[self.at(device, h)?].as_ref()
    }

    fn put(&mut self, device: usize, key: Option<Key>, shaders: Shaders, made: Made) -> Handle {
        if self.device != device {
            self.held.clear();
            self.device = device;
        }
        self.serial = self.serial.wrapping_add(1).max(1);
        let one = Some(Held { serial: self.serial, key, shaders, made });
        let at = self.held.iter().position(Option::is_none).unwrap_or(self.held.len());
        if at == self.held.len() {
            self.held.push(one);
        } else {
            self.held[at] = one;
        }
        u64::from(self.serial) << 32 | at as u64
    }

    fn take(&mut self, device: usize, h: Handle) -> Option<Held> {
        let at = self.at(device, h)?;
        self.held[at].take()
    }

    /// The programs held.
    pub fn count(&self) -> usize {
        self.held.iter().flatten().count()
    }
}

/// The lifetime owner. Taken alone: no other lock is held with it.
pub static GRAPHICS: SpinMutex<GraphicsState> = SpinMutex::new(GraphicsState::new());

/// How a request went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Got {
    /// The program, or 0: refused, said. The self-checks' seam takes one without there being a device to hold it.
    pub handle: Handle,
    pub made: bool,
    /// It is of the shipped stages.
    pub embedded: bool,
    /// The overrides lost on the way, each by the name it is counted under.
    pub lost: Vec<String>,
}

/// Every one of `modules` on `dev`, or none.
fn shaders(dev: &impl PassDevice, label: &str, modules: &[Module]) -> Option<Shaders> {
    let mut made = Shaders::default();
    for (at, kind) in KINDS.iter().enumerate() {
        let Some((_, spirv)) = modules.iter().find(|m| m.0 == *kind) else { continue };
        let end = ["vs", "fs", "ts", "ms", "gs"][at];
        match dev.shader(spirv, *kind, &format!("vk {label} {end}")) {
            Ok(id) => made[at] = id,
            Err(_) => {
                made.into_iter().for_each(|id| dev.drop_shader(id));
                return None;
            }
        }
    }
    Some(made)
}

/// Runs `f`, a climb, over the device or the seam in its place, and keeps what it made.
fn run(
    dev: Option<&impl PassDevice>,
    key: Option<Key>,
    f: impl FnOnce(&mut dyn FnMut(&Offer) -> bool) -> (End, Vec<String>),
) -> (Got, Option<Prints>) {
    let mut taken = None;
    let mut take = |o: &Offer| {
        let module = |k| o.modules.iter().find(|m| m.0 == k).map_or(&[][..], |m| &m.1);
        let offered = Offered {
            label: Lent::of(o.label),
            a: Lent::bytes(module(ShaderKind::Vertex)),
            b: Lent::bytes(module(ShaderKind::Fragment)),
            a_text: Lent::of(&o.text.vs),
            b_text: Lent::of(&o.text.fs),
            slot: key.map_or(u32::MAX, |k| k.id as u32),
            pass: PASS_PROGRAMS,
            last: 0,
        };
        if let Some(code) = slots::seam(&offered) {
            return code == 0;
        }
        taken = dev.and_then(|d| shaders(d, o.label, o.modules));
        taken.is_some()
    };
    let (end, lost) = f(&mut take);
    let mut got = Got { lost, ..Got::default() };
    match end {
        End::Kept(p) => return (got, Some(p)),
        End::Nothing => {}
        End::Made(m) => {
            (got.made, got.embedded) = (true, m.embedded);
            if let Some((dev, shaders)) = dev.zip(taken) {
                got.handle = GRAPHICS.lock().put(dev.key(), key, shaders, m);
            }
        }
    }
    (got, None)
}

/// Program `key`, built by its ladder ([`climb`]). `held`, when its text is still the one asked for, is answered itself;
/// else it stands beside the new one and stays the caller's to free.
pub fn get(
    dev: Option<&impl PassDevice>,
    key: Key,
    ask: Ask,
    held: Handle,
    device: DeviceOpts,
    with: &dyn Compiler,
) -> Got {
    if !slots::may_load(dev) {
        return Got::default();
    }
    let on = dev.map_or(0, PassDevice::key);
    let was = GRAPHICS.lock().find(on, held).filter(|h| h.key == Some(key)).map(|h| (h.made.prints, h.made.embedded));
    let (got, kept) = run(dev, Some(key), |take| {
        climb(key, ask, was, &mut Live(key), device, with, take, &mut HostLog)
    });
    let Some(prints) = kept else { return got };
    let mut s = GRAPHICS.lock();
    let Some(at) = s.at(on, held) else { return got };
    if let Some(h) = &mut s.held[at] {
        h.made.prints = prints;
    }
    Got { handle: held, made: true, embedded: ask.embedded, ..got }
}

/// The program after `h`, whose pipeline was refused and which is freed: the shipped one, when `h` was not of that text.
pub fn next(dev: &impl PassDevice, h: Handle, device: DeviceOpts, with: &dyn Compiler) -> Got {
    next_of(dev, h, Live, device, with)
}

fn next_of<T: Texts>(
    dev: &impl PassDevice,
    h: Handle,
    texts: impl FnOnce(Key) -> T,
    device: DeviceOpts,
    with: &dyn Compiler,
) -> Got {
    if !chain::on_game_thread() {
        return Got::default();
    }
    let Some(was) = release(dev, h) else { return Got::default() };
    let Some(key) = was.key.filter(|_| !was.made.embedded) else { return Got::default() };
    let tried = was.made.prints.vk;
    let climb = |take: &mut dyn FnMut(&Offer) -> bool| {
        let mut lost = Vec::new();
        let end = shipped(key, &spec(key.id), tried, &mut texts(key), device, with, take, &mut lost, &mut HostLog);
        (end, lost)
    };
    run(Some(dev), Some(key), climb).0
}

/// How a text the shim gives is translated.
#[derive(Clone, Copy, Debug, Default)]
pub struct Form {
    pub gl_depth: bool,
    pub pull: bool,
    /// The fragment stage is a content author's, compiled with exact arithmetic.
    pub exact: bool,
}

/// A program of the pair `text`, its samplers on `units`: a self-check's or a content's.
pub fn of_text(
    dev: &impl PassDevice,
    label: &str,
    (vs, fs): (&str, &str),
    units: &BTreeMap<String, u32>,
    form: Form,
    device: DeviceOpts,
    with: &dyn Compiler,
) -> Got {
    let mut vk = glsl_translate_graphics(vs, fs, units, form.gl_depth, &[], 0, form.pull, device.scalar_blocks);
    if form.exact {
        spirv_exact::mark(&mut vk);
    }
    of_program(dev, label, vk, with)
}

/// Prints of a text with nothing to compare it against as GL would compile it.
fn alone(vk: &GlslProgramOut) -> Prints {
    let print = vk_print(vk);
    Prints { gl: print, vk: print }
}

/// A program of `vk`, already translated.
pub fn of_program(dev: &impl PassDevice, label: &str, vk: GlslProgramOut, with: &dyn Compiler) -> Got {
    if !chain::on_game_thread() {
        return Got::default();
    }
    let text = Text { prints: alone(&vk), geom: String::new(), vk };
    let s = Spec { by: "AlloyRenderer", label: label.into(), fall: Fall::Never };
    run(Some(dev), None, |take| {
        (offer(&s, text, false, with, take, &mut HostLog).map_or(End::Nothing, End::Made), Vec::new())
    })
    .0
}

/// Compiles content program `label`, translated as `t`, `deferred` one that fills the G-buffer and so may write the
/// reflection record. Any thread; [`adopt`] makes the program of it.
pub fn compile(
    label: &str,
    t: GlslProgramOut,
    deferred: bool,
    with: &dyn Compiler,
) -> Result<(Made, Vec<Module>), String> {
    let modules = stages(&t, "", label, with).map_err(|e| refusal("AlloyRenderer", label, &e))?;
    let text = Text { prints: alone(&t), geom: String::new(), vk: t };
    let mut made = Made::of(label, text, &modules, false);
    if !deferred {
        made.writes &= !WRITES_REFLECTION;
    }
    Ok((made, modules))
}

/// The program of what [`compile`] gave, on `dev`; 0 when it refused a module.
pub fn adopt(dev: &impl PassDevice, made: &Made, modules: &[Module]) -> Handle {
    let Some(on) = shaders(dev, &made.label, modules) else { return 0 };
    GRAPHICS.lock().put(dev.key(), None, on, made.clone())
}

fn release(dev: &impl PassDevice, h: Handle) -> Option<Held> {
    let held = GRAPHICS.lock().take(dev.key(), h)?;
    held.shaders.iter().for_each(|&id| dev.drop_shader(id));
    Some(held)
}

/// Frees program `h` and its modules; the pipelines made of them are their makers'. False for one that is not held.
pub fn free(dev: &impl PassDevice, h: Handle) -> bool {
    release(dev, h).is_some()
}

/// What a holder reads of a program.
pub struct View<'a> {
    pub label: &'a str,
    /// The program of the table it is and the print of its Vulkan text; `None` for one of a text the shim gave.
    pub of: Option<(Id, [u8; 32])>,
    /// The modules by [`KINDS`]: vertex, fragment, task, mesh, geometry; null for a stage it has none of.
    pub shaders: Shaders,
    pub declares: &'a GlslProgramOut,
    pub layout: &'a Layout,
    /// `WRITES_*`.
    pub writes: u32,
    pub embedded: bool,
}

/// Runs `f` over program `h`; `None` for one that is not held on `dev`. `f` takes no lock.
pub fn with<T>(dev: &impl PassDevice, h: Handle, f: impl FnOnce(&View) -> T) -> Option<T> {
    let s = GRAPHICS.lock();
    let p = s.find(dev.key(), h)?;
    let m = &p.made;
    Some(f(&View {
        label: &m.label,
        of: p.key.map(|k| (k.id, m.prints.vk)),
        shaders: p.shaders,
        declares: &m.declares,
        layout: &m.layout,
        writes: m.writes,
        embedded: m.embedded,
    }))
}

/// [`current`]: the text as GL would compile it is the program's.
pub const CURRENT_GL: u32 = 1;
/// [`current`]: the text as Vulkan GLSL is.
pub const CURRENT_VK: u32 = 2;

/// Is program `h`'s text still what the chain gives? `CURRENT_*` bits, and the name an override that broke the program's
/// contract is counted under.
pub fn current(dev: &impl PassDevice, h: Handle, device: DeviceOpts) -> (u32, Option<&'static str>) {
    let was = GRAPHICS.lock().find(dev.key(), h).and_then(|p| Some((p.key?, p.made.prints)));
    let Some((key, was)) = was.filter(|_| chain::on_game_thread()) else { return (0, None) };
    let Ok(t) = Live(key).text(false, &mut HostLog) else { return (0, None) };
    let lost = t.fell_back.then(|| broken(key.id));
    let now = Text::of(key, Ok(t), device);
    let gl = if now.prints.gl == was.gl { CURRENT_GL } else { 0 };
    let vk = if now.vk.error.is_none() && now.prints.vk == was.vk { CURRENT_VK } else { 0 };
    (gl | vk, lost)
}

// whole shipped stages go through the translator there: minutes under Miri
#[cfg(all(test, not(miri)))]
mod tests;
