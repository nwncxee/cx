//! The warm-up: every program there is a number for ([`list`]), compiled before the first frame that draws it. A program is
//! listed by the tables its load reads and its stages are those the load would compile, so what is warmed is what is asked
//! for.
//!
//! It goes in two steps. [`early`], as the window opens, queues the shipped texts for the worker, which reaches neither the
//! resource chain nor the device. [`now`], as the world's renderer is made, ends that, takes the texts as the chain has them
//! and returns once all are compiled and the compute pipelines are made.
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
use cx_core::alloy::shader::tokens::Sizes;
use cx_host::platform::sync::SpinMutex;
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
    Program(Id, ResolvedText),
    Dispatch(Dispatch, Text),
    Slot(Slot, Rung),
}

const fn key(id: Id) -> Key {
    Key { id, variant: Variant::PLAIN }
}

/// The first text `e`'s load would try; `None` where it has none. `embedded`: as it ships.
fn read(e: Entry, embedded: bool, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> Option<Piece> {
    Some(match e {
        Entry::Program(id) => {
            Piece::Program(id, program::resolve(key(id), Opts { embedded, quiet: false, sizes }, chain, log).ok()?)
        }
        Entry::Dispatch(d, at) => {
            let from = if embedded { From::Embedded } else { From::Chain };
            Piece::Dispatch(d, dispatch::resolve(&d, at, from, sizes, chain, log).text?)
        }
        Entry::Slot(s) => Piece::Slot(s, texts::resolve(&s, None, sizes, chain, log).rungs.into_iter().next()?),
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
}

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
        match self {
            Self::Program(id, t) => {
                let _ = graphics::build(key(*id), t.clone(), device, &asked);
            }
            Self::Dispatch(d, text) => {
                let _ = dispatches::build(d, text, &dispatch::translate(d, text, device), &asked, &mut Mute);
            }
            Self::Slot(s, rung) => {
                if let Ok(t) = texts::translate(s, rung, &[], sizes, device, &mut Mute) {
                    let _ = build::build(&t, &s.name(), &asked);
                }
            }
        }
        asked.0.into_inner()
    }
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
    /// Compiles what nothing holds of `pieces`' stages, having called `tell` if there is any; every stage.
    fn compile(&self, pieces: &[Piece], tell: &dyn Fn()) -> Vec<Stage> {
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
        all
    }
}

/// The most threads that make pipelines at once.
const MOST_PIPES: usize = 8;

/// The device's compute pipelines made ahead of their first use.
trait Pipes: Sync {
    /// Its cache came off the disk: the driver has them.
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

fn pipelines(stages: &[Stage], cpus: usize, modules: &dyn Modules, pipes: &dyn Pipes) {
    if pipes.seeded() {
        return;
    }
    let held: Vec<Vec<u8>> = stages.iter().filter(|s| s.is_compute()).filter_map(|s| modules.held(s)).collect();
    pipes.begin(&held.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let threads = held.len().min(MOST_PIPES);
    worker::each(threads, cpus, &|| true, &|_| while pipes.run() {});
    pipes.merge();
}

/// Which device has had its early step.
struct WarmState {
    early: usize,
}

static WARM: SpinMutex<WarmState> = SpinMutex::new(WarmState { early: 0 });

struct Early {
    caps: Caps,
    cpus: usize,
    sizes: Sizes,
}

impl Job for Early {
    fn run(self: Box<Self>, _: &dyn Compiler) {
        self.over(&Resident, &api::tc_owe_notice);
    }
}

impl Early {
    fn over(&self, modules: &dyn Modules, tell: &dyn Fn()) {
        let mut pieces = Vec::new();
        for e in list(&self.caps) {
            if !worker::going() {
                return;
            }
            pieces.extend(read(e, true, &self.sizes, &mut Empty, &mut Mute));
        }
        let run = Run { cpus: self.cpus, device: self.caps.device, sizes: self.sizes, modules, going: &worker::going };
        run.compile(&pieces, tell);
    }
}

/// Queues the shipped texts, once a device; nothing where its pipeline cache came off the disk, which a run that had
/// compiled them left. The calling thread is the game's from here on.
pub fn early(dev: &Device, caps: Caps, cpus: usize) {
    // off the device's thread it is refused
    let Ok(seeded) = api::pipe_cache_seeded(dev) else { return };
    chain::claim_game_thread();
    if !seeded {
        queue(crate::device::PassDevice::key(dev), caps, cpus);
    }
}

fn queue(on: usize, caps: Caps, cpus: usize) {
    if core::mem::replace(&mut WARM.lock().early, on) != on {
        worker::push(Box::new(Early { caps, cpus, sizes: chain::sizes() }), Rank::Warm);
    }
}

/// Ends the early step and compiles every program as the resource chain has it, then makes the compute pipelines.
pub fn now(dev: &Device, caps: Caps, cpus: usize) {
    if api::pipe_cache_seeded(dev).is_ok() && chain::on_game_thread() {
        over_chain(crate::device::PassDevice::key(dev), &caps, cpus, &Resident, &tell, dev);
    }
}

fn over_chain(on: usize, caps: &Caps, cpus: usize, modules: &dyn Modules, tell: &dyn Fn(), pipes: &dyn Pipes) {
    // a window made anew has nothing left to queue
    WARM.lock().early = on;
    worker::end_warm();
    let sizes = chain::sizes();
    let pieces: Vec<Piece> =
        chain::ahead(|c| list(caps).into_iter().filter_map(|e| read(e, false, &sizes, c, &mut Mute)).collect());
    let run = Run { cpus, device: caps.device, sizes, modules, going: &|| true };
    pipelines(&run.compile(&pieces, tell), cpus, modules, pipes);
}

/// The device is about to go: the next one starts anew.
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
