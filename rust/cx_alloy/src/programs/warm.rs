//! The warm-up: every program there is a number for ([`list`]), compiled before the first frame that draws it. A program is
//! listed by the tables its load reads and its stages are those the load would compile, so what is warmed is what is asked
//! for.
//!
//! It goes in two steps. [`early`], as the window opens, queues the shipped texts for the worker, which reaches neither the
//! resource chain nor the device. [`now`], as the world's renderer is made, ends that, takes the texts as the chain has them
//! and returns once all are compiled and the compute pipelines are made.
//!
//! Another chain, a server's with shaders of its own, changes the world's programs while the game runs: [`world`] has the
//! worker compile them, and their old ones draw until [`world_runs`] says that it is done.
//!
//! Both go by the modules, never by whether the device's pipeline cache came off the disk: that file is the driver's and
//! outlives an update of CX, whose changed shaders it has never seen. Beside such a cache only the stages compiled this
//! session have a pipeline to make.
//!
//! What a program declares, refuses or falls back to is its load's to say and to count, a stage the compiler refused here
//! included, which it does not compile again. The programs left out are those whose text the shim makes: the post stack's
//! hosted stage, the interface's windows and content, and a model view's weighted passes.
//!
//! **Thread:** the game's, but for the job. **Locks:** none is held while a text is read or compiled.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use cx_core::alloy::pass::hdr_space::{SLOT_SPACE, group_for};
use cx_core::alloy::pass::post::bloom_group_for;
use cx_core::alloy::pass::ssr::{self, dry_group};
use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::dispatch::{self, At, Dispatch, From, Made, Text, WAVE};
use cx_core::alloy::shader::overrides::Source;
use cx_core::alloy::shader::program::{self, DeviceOpts, IDS, Id, Key, Opts, ResolvedText, Variant};
use cx_core::alloy::shader::slots::{self as texts, Rung, Slot};
use cx_core::alloy::shader::surfaces::Surfaces;
use cx_core::alloy::shader::tokens::Sizes;
use cx_core::graphics::infra::content_hash;
use cx_host::platform::clock::monotonic_secs_f64;
use cx_host::platform::sync::SpinMutex;
use cx_host::services::alloy::load_builds;
use cx_vk::Device;
use cx_vk::api;
use cx_vk::types::ShaderKind;

use super::build::{self, Compiler, tell};
use super::source::{self as chain, Empty, Mute};
use super::worker::{self, Job, Rank};
use super::{dispatch as dispatches, graphics, slots};
use crate::{PASS_BLOOM, PASS_HDR_SPACE, PASS_OIT, PASS_SSR, PASS_STACK, bloom, oit, stack};

/// What the device settles about the list and its texts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Caps {
    /// It runs wave operations, and mesh shaders.
    pub wave: bool,
    pub mesh: bool,
    /// The most invocations a workgroup may have.
    pub invocations: u32,
    /// The bloom's levels are packed.
    pub packed: bool,
    pub device: DeviceOpts,
}

impl Caps {
    pub fn of(dev: &Device, packed: bool, device: DeviceOpts) -> Self {
        let (f, c) = (api::dev_features(dev), api::dev_caps(dev));
        let invocations = u32::try_from(c.max_compute_invocations).unwrap_or(0);
        Self { wave: f.wave_ops != 0, mesh: f.mesh_shaders != 0, invocations, packed, device }
    }

    /// What the pass asks for its dispatch at.
    fn at(&self, pass: u8, slot: u8) -> At {
        let side = match (pass, slot) {
            (PASS_HDR_SPACE, SLOT_SPACE) | (PASS_OIT, oit::SLOT_COMPOSITE) => group_for(self.invocations),
            (PASS_SSR, ssr::SLOT_DRY) => dry_group(self.invocations),
            (PASS_BLOOM, bloom::SLOT_CHAIN) => bloom_group_for(self.invocations),
            _ => 0,
        };
        At { side: side as u32, wave: self.wave, packed: self.packed }
    }
}

/// A program on the list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Entry {
    Program(Id),
    Dispatch(Dispatch, At),
    Slot(Slot),
}

impl Entry {
    fn name(&self) -> String {
        match self {
            Self::Program(id) => alloc::format!("{id:?}"),
            Self::Dispatch(d, _) => d.label.into(),
            Self::Slot(s) => s.name(),
        }
    }
}

/// Every program `caps`'s device can be asked for, the world's first.
fn list(caps: &Caps) -> Vec<Entry> {
    let drawn = |id: Id| match id {
        // not a program
        Id::ContentLit => false,
        Id::RainMesh | Id::SnowMesh => caps.mesh,
        _ => true,
    };
    // a stage that is the wave form itself, beside one that takes it where it can
    let runs = |d: &Dispatch| caps.wave || !matches!(d.made, Made::Held { define, .. } if define.contains(WAVE));
    let places = || (0..=u8::MAX).flat_map(|pass| (0..=u8::MAX).map(move |slot| (pass, slot)));
    let mut all: Vec<Entry> = IDS.iter().filter(|id| drawn(**id)).map(|id| Entry::Program(*id)).collect();
    all.extend(places().filter_map(|(pass, slot)| {
        let d = dispatches::find(pass, slot.into()).filter(runs)?;
        Some(Entry::Dispatch(d, caps.at(pass, slot)))
    }));
    let ours = places().filter(|p| *p != (PASS_STACK, stack::SLOT_HOSTED));
    all.extend(ours.filter_map(|(pass, slot)| slots::find(pass, slot.into())).map(Entry::Slot));
    all
}

/// The text of a program, as plain text.
enum Piece {
    Program(Key, ResolvedText),
    Dispatch(Dispatch, Text),
    Slot(Slot, Rung),
}

/// Why an entry whose stage breaks its own contract has no text.
const NO_TEXT: &str = "its stage breaks a contract of its own";

const fn key(id: Id) -> Key {
    Key { id, variant: Variant::PLAIN }
}

/// The first text `e`'s load would try, or why it has none. `embedded`: as it ships.
fn read(
    e: Entry,
    embedded: bool,
    sizes: &Sizes,
    chain: &mut dyn Source,
    log: &mut dyn Log,
) -> Result<Piece, &'static str> {
    Ok(match e {
        Entry::Program(id) => {
            Piece::Program(key(id), program::resolve(key(id), Opts { embedded, quiet: false, sizes }, chain, log)?)
        }
        Entry::Dispatch(d, at) => {
            let from = if embedded { From::Embedded } else { From::Chain };
            Piece::Dispatch(d, dispatch::resolve(&d, at, from, sizes, chain, log).text.ok_or(NO_TEXT)?)
        }
        Entry::Slot(s) => Piece::Slot(s, texts::resolve(&s, None, sizes, chain, log).rungs.into_iter().next().ok_or(NO_TEXT)?),
    })
}

/// One stage to compile.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Stage {
    text: String,
    name: String,
    kind: u8,
}

impl Stage {
    fn lent(&self) -> (&str, &str, ShaderKind) {
        (&self.text, &self.name, ShaderKind::from_u8(self.kind).unwrap_or(ShaderKind::Compute))
    }

    fn is_compute(&self) -> bool {
        self.kind == ShaderKind::Compute as u8
    }

    fn mark(&self) -> (u64, u8) {
        (content_hash(self.text.as_bytes()), self.kind)
    }
}

/// Stages by the hash of their text and their kind.
type Marks = BTreeSet<(u64, u8)>;

/// The compiler that only writes down what it is asked for: the load's own build says which stages it needs.
#[derive(Default)]
struct Asked(RefCell<Vec<Stage>>);

impl Compiler for Asked {
    fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String> {
        self.0.borrow_mut().push(Stage { text: text.into(), name: name.into(), kind: kind as u8 });
        Ok(Vec::new())
    }
}

impl Piece {
    /// The stages its load would compile. Any thread.
    fn stages(&self, sizes: &Sizes, device: DeviceOpts) -> Vec<Stage> {
        let asked = Asked::default();
        // a text with no Vulkan form asks for none, and its load says so
        let _ = self.build(sizes, device, &asked, &mut Mute);
        asked.0.into_inner()
    }

    /// Builds it through `with` as its load would, its modules dropped; `Err` says why it does not build. Any thread.
    fn build(&self, sizes: &Sizes, device: DeviceOpts, with: &dyn Compiler, log: &mut dyn Log) -> Result<(), String> {
        match self {
            Self::Program(key, t) => {
                graphics::build(*key, t.clone(), device, with).map(drop).map_err(|e| e.said())
            }
            Self::Dispatch(d, text) => {
                dispatches::build(d, text, &dispatch::translate(d, text, device), with, log).map(drop)
            }
            Self::Slot(s, rung) => {
                let t = texts::translate(s, rung, &[], sizes, device, log)?;
                build::build(&t, &s.name(), with).map(drop).map_err(|e| e.said())
            }
        }
    }
}

/// A program as it ships, for a check that builds them all with no game and no device (`cx_shader_check`).
pub struct Shipped {
    pub name: String,
    text: Result<Piece, &'static str>,
    /// What was said while its text was read.
    said: Vec<(bool, String)>,
    sizes: Sizes,
    device: DeviceOpts,
}

impl Shipped {
    /// Builds it through `with` as its load would. `Err` says why it does not build, after what was said as its text was
    /// read (a file it names and nobody has), or what a player's log would always say of it. Any thread.
    pub fn build(&self, with: &dyn Compiler) -> Result<(), String> {
        let mut said = self.said.clone();
        let text = self.text.as_ref().map_err(|why| String::from(*why));
        if let Err(why) = text.and_then(|t| t.build(&self.sizes, self.device, with, &mut said)) {
            return Err(said.into_iter().map(|line| line.1 + "\n").collect::<String>() + &why);
        }
        said.into_iter().find(|line| line.0).map_or(Ok(()), |line| Err(line.1))
    }
}

/// Every program `caps`'s device can be asked for, as it ships, and the cuts of each that has them.
pub fn shipped(caps: &Caps, sizes: &Sizes) -> Vec<Shipped> {
    let keep = |name, read: &dyn Fn(&mut Vec<(bool, String)>) -> Result<Piece, &'static str>| {
        let mut said = Vec::new();
        let text = read(&mut said);
        Shipped { name, text, said, sizes: *sizes, device: caps.device }
    };
    let mut all: Vec<Shipped> =
        list(caps).into_iter().map(|e| keep(e.name(), &|log| read(e, true, sizes, &mut Empty, log))).collect();
    for (id, on) in IDS.iter().flat_map(|id| Surfaces::CUTS.map(|on| (*id, on))).filter(|(id, on)| id.takes(*on)) {
        let key = Key { id, variant: Variant { on, ..Variant::PLAIN } };
        all.push(keep(alloc::format!("{id:?}, {on:?}"), &|log| {
            let opts = Opts { embedded: true, quiet: false, sizes };
            Ok(Piece::Program(key, program::resolve(key, opts, &mut Empty, log)?))
        }));
    }
    all
}

/// Where modules are kept.
trait Modules: Sync {
    /// Which of `stages` nothing holds.
    fn missing(&self, stages: &[Stage]) -> Vec<bool>;
    /// Compiles `s` and keeps its module; a refusal is its load's to say.
    fn make(&self, s: &Stage);
    fn held(&self, s: &Stage) -> Option<Vec<u8>>;
}

/// The toolchain's resident cache, over its files.
struct Resident;

impl Modules for Resident {
    fn missing(&self, stages: &[Stage]) -> Vec<bool> {
        let lent: Vec<_> = stages.iter().map(Stage::lent).collect();
        let mut missed = alloc::vec![false; lent.len()];
        api::tc_precompile_misses(&lent, &mut missed);
        missed
    }

    fn make(&self, s: &Stage) {
        api::tc_precompile(&[s.lent()]);
    }

    fn held(&self, s: &Stage) -> Option<Vec<u8>> {
        api::tc_try_cached(&s.text, s.lent().2).map(|r| r.spirv)
    }
}

/// How a warm-up runs.
struct Run<'a> {
    cpus: usize,
    device: DeviceOpts,
    sizes: Sizes,
    modules: &'a dyn Modules,
    /// Whether to go on.
    going: &'a (dyn Fn() -> bool + Sync),
}

impl Run<'_> {
    /// Compiles what nothing holds of `pieces`' stages, having called `tell` if there is any; every stage, and which
    /// of them nothing held.
    fn compile(&self, pieces: &[Piece], tell: &dyn Fn()) -> (Vec<Stage>, Marks) {
        let done = SpinMutex::new(Vec::with_capacity(pieces.len()));
        worker::each(pieces.len(), self.cpus, self.going, &|i| {
            let stages = pieces[i].stages(&self.sizes, self.device);
            let missing = self.modules.missing(&stages);
            done.lock().push((i, stages, missing));
        });
        let mut done = done.into_inner();
        done.sort_by_key(|d| d.0);
        let (mut all, mut todo) = (Vec::new(), Vec::new());
        for (_, stages, missing) in done {
            todo.extend(missing.iter().enumerate().filter(|m| *m.1).map(|m| all.len() + m.0));
            all.extend(stages);
        }
        // programs share stages: the lit vertex stage is every lit one's
        let mut seen = BTreeSet::new();
        todo.retain(|&i| seen.insert((&all[i].text, all[i].kind)));
        if !todo.is_empty() {
            tell();
            worker::each(todo.len(), self.cpus, self.going, &|i| self.modules.make(&all[todo[i]]));
        }
        let fresh = todo.iter().map(|&i| all[i].mark()).collect();
        (all, fresh)
    }
}

/// The most threads that make pipelines at once.
const MOST_PIPES: usize = 8;

/// The device's compute pipelines made ahead of their first use.
trait Pipes: Sync {
    /// Its cache came off the disk: the driver has those of every stage an earlier session compiled.
    fn seeded(&self) -> bool;
    fn begin(&self, modules: &[&[u8]]);
    /// Makes the next one; false when none is left. Any thread.
    fn run(&self) -> bool;
    fn merge(&self);
}

impl Pipes for Device {
    fn seeded(&self) -> bool {
        api::pipe_cache_seeded(self).unwrap_or(false)
    }

    fn begin(&self, modules: &[&[u8]]) {
        // the device has said why it refused
        let _ = api::pipe_warm_compute_begin(self, modules);
    }

    fn run(&self) -> bool {
        api::pipe_warm_compute_run(self).unwrap_or(false)
    }

    fn merge(&self) {
        let _ = api::pipe_warm_compute_merge(self);
    }
}

/// Makes the compute pipelines of `stages`; where the device's cache came off the disk, of the `fresh` ones alone.
fn pipelines(stages: &[Stage], fresh: &Marks, cpus: usize, modules: &dyn Modules, pipes: &dyn Pipes) {
    let every = !pipes.seeded();
    let wanted = stages.iter().filter(|s| s.is_compute() && (every || fresh.contains(&s.mark())));
    let held: Vec<Vec<u8>> = wanted.filter_map(|s| modules.held(s)).collect();
    if held.is_empty() {
        return;
    }
    pipes.begin(&held.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let threads = held.len().min(MOST_PIPES);
    worker::each(threads, cpus, &|| true, &|_| while pipes.run() {});
    pipes.merge();
}

struct WarmState {
    /// The device that has had its early step.
    early: usize,
    /// What the early step found nobody held, for [`now`] to make the pipelines of.
    fresh: Marks,
    /// The [`World`]s that are.
    worlds: u32,
}

static WARM: SpinMutex<WarmState> = SpinMutex::new(WarmState { early: 0, fresh: Marks::new(), worlds: 0 });

struct Early {
    caps: Caps,
    cpus: usize,
    sizes: Sizes,
}

impl Job for Early {
    fn run(self: Box<Self>, _: &dyn Compiler) {
        let fresh = self.over(&Resident, &api::tc_owe_notice);
        // `now` waits for this job before it looks
        WARM.lock().fresh.extend(fresh);
    }
}

impl Early {
    fn over(&self, modules: &dyn Modules, tell: &dyn Fn()) -> Marks {
        let mut pieces = Vec::new();
        for e in list(&self.caps) {
            if !worker::going() {
                return Marks::new();
            }
            pieces.extend(read(e, true, &self.sizes, &mut Empty, &mut Mute));
        }
        let run = Run { cpus: self.cpus, device: self.caps.device, sizes: self.sizes, modules, going: &worker::going };
        run.compile(&pieces, tell).1
    }
}

/// Queues the shipped texts, once a device; a session that finds every module held compiles nothing and says nothing.
/// The calling thread is the game's from here on.
pub fn early(dev: &Device, caps: Caps, cpus: usize) {
    // off the device's thread it is refused
    if api::pipe_cache_seeded(dev).is_err() {
        return;
    }
    chain::claim_game_thread();
    queue(crate::device::PassDevice::key(dev), caps, cpus);
}

fn queue(on: usize, caps: Caps, cpus: usize) {
    if core::mem::replace(&mut WARM.lock().early, on) != on {
        worker::push(Box::new(Early { caps, cpus, sizes: chain::sizes() }), Rank::Warm);
    }
}

/// Ends the early step and compiles every program as the resource chain has it, then makes the compute pipelines.
pub fn now(dev: &Device, caps: Caps, cpus: usize) {
    if api::pipe_cache_seeded(dev).is_ok() && chain::on_game_thread() {
        let from = monotonic_secs_f64();
        over_chain(crate::device::PassDevice::key(dev), &caps, cpus, &Resident, &tell, dev);
        load_builds::built_here((monotonic_secs_f64() - from) * 1000.0, format_args!("the warm-up of the programs"));
    }
}

fn over_chain(on: usize, caps: &Caps, cpus: usize, modules: &dyn Modules, tell: &dyn Fn(), pipes: &dyn Pipes) {
    // a window made anew has nothing left to queue
    WARM.lock().early = on;
    worker::end_warm();
    let sizes = chain::sizes();
    let pieces: Vec<Piece> =
        chain::ahead(|c| list(caps).into_iter().filter_map(|e| read(e, false, &sizes, c, &mut Mute).ok()).collect());
    let run = Run { cpus, device: caps.device, sizes, modules, going: &|| true };
    let (stages, mut fresh) = run.compile(&pieces, tell);
    let early = core::mem::take(&mut WARM.lock().fresh);
    fresh.extend(early);
    pipelines(&stages, &fresh, cpus, modules, pipes);
}

/// The world's programs, compiled as the resource chain had them when it was made.
struct World {
    pieces: Vec<Piece>,
    device: DeviceOpts,
    cpus: usize,
    sizes: Sizes,
}

impl World {
    fn read(device: DeviceOpts, cpus: usize) -> Self {
        let sizes = chain::sizes();
        let ids = &IDS[..=Id::Glass as usize];
        let of = |c: &mut dyn Source, id: &Id| read(Entry::Program(*id), false, &sizes, c, &mut Mute);
        let pieces = chain::ahead(|c| ids.iter().filter_map(|id| of(c, id).ok()).collect());
        WARM.lock().worlds += 1;
        Self { pieces, device, cpus, sizes }
    }

    fn over(&self, modules: &dyn Modules, tell: &dyn Fn()) {
        let run = Run { cpus: self.cpus, device: self.device, sizes: self.sizes, modules, going: &worker::going };
        run.compile(&self.pieces, tell);
    }
}

impl Job for World {
    fn run(self: Box<Self>, _: &dyn Compiler) {
        self.over(&Resident, &api::tc_owe_notice);
    }
}

/// It has run, or was dropped with its queue.
impl Drop for World {
    fn drop(&mut self) {
        WARM.lock().worlds -= 1;
    }
}

/// Has the worker compile the world's programs as the resource chain has them now, for their loads to find.
pub fn world(dev: &Device, device: DeviceOpts, cpus: usize) {
    if api::pipe_cache_seeded(dev).is_ok() && chain::on_game_thread() {
        worker::push(Box::new(World::read(device, cpus)), Rank::First);
    }
}

/// Whether the worker is still at [`world`]'s programs. Game thread.
pub fn world_runs() -> bool {
    worker::help();
    WARM.lock().worlds != 0
}

/// The device is about to go: the next one starts anew. What the early step compiled stays marked, since its modules are
/// held from here on and only the marks say that they have no pipeline yet.
pub fn forget() {
    WARM.lock().early = 0;
}

/// Compiles what nothing holds of `stages` and keeps it, saying so first. Game thread.
pub fn batch(stages: &[(&str, &str, ShaderKind)], cpus: usize) {
    let mut missed = alloc::vec![false; stages.len()];
    if api::tc_precompile_misses(stages, &mut missed) == 0 {
        return;
    }
    let todo: Vec<_> = stages.iter().zip(missed).filter(|s| s.1).map(|s| *s.0).collect();
    tell();
    worker::each(todo.len(), cpus, &|| true, &|i| {
        api::tc_precompile(&todo[i..=i]);
    });
}

#[cfg(test)]
mod tests;
