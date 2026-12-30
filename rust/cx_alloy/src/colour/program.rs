//! The colour programs Rust draws with, and the pipelines made of them.
//!
//! A colour program's texts and modules are [`crate::programs::graphics`]'s; the shim fills its loose block (`VkProg`). It has the program registered here once, cold ([`register`]),
//! and gets a [`ProgHandle`]. From then a Rust pass asks for the
//! program's pipeline under a [`PipeState`] (the vertex format, the targets, blend, depth and raster state: its
//! variant and draw state), made on first ask and kept until the program is removed. Freeing the program
//! (`VkProgFree`) removes it, destroying its pipelines; the modules stay
//! that table's, which frees them after.
//!
//! A worker builds most pipelines, so a pass has taken its program before anyone knows that the driver takes it, and it is a
//! draw that finds the refusal. It is kept by the program's text, and the pass is told once ([`ColourState::take_unheard`]):
//! it asks for its programs again, and hears the refusal where it chooses what follows, the shipped stages or nothing.

use alloc::string::String;
use alloc::vec::Vec;

use cx_core::alloy::shader::program::{IDS, Id};
use cx_host::platform::sync::SpinMutex;
use cx_host::services::alloy::load_builds;
use cx_vk::error::Refusal;
use cx_vk::types::{
    AttachmentBlend, AttachmentFormats, DepthState, MAX_COLORS, PipelineDescFfi, PipelineId, RasterState, ShaderId,
    VertexLayoutId,
};

use super::declared;
use super::plan::{self, PlanEntry};
use crate::device::PassDevice;
use crate::programs::graphics;

/// A registered program: its slot in the low word, its registration's serial in the high one (0 is none), so a
/// handle outliving its program, or its device, finds nothing.
pub type ProgHandle = u64;

/// A pipeline variant's fixed state (everything of [`PipelineDescFfi`] but the modules): one pipeline per
/// program and distinct state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PipeState {
    pub layout: VertexLayoutId,
    /// [`cx_vk::types::Topology`]
    pub topo: u8,
    pub raster: RasterState,
    pub depth: DepthState,
    pub blend: [AttachmentBlend; MAX_COLORS],
    pub targets: AttachmentFormats,
    pub alpha_to_coverage: u8,
    /// A pipeline the area's prewarm also builds (a material's), so a build of it on the frame thread counts as a
    /// missed prewarm in the device's hitch tally.
    pub prewarmed: u8,
}

/// A program's modules, which stay their owner's; null for a stage it lacks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stages {
    pub vs: ShaderId,
    /// Between the vertices and the fragments (the lightmap bake's).
    pub gs: ShaderId,
    /// In place of the vertex stage (the precipitation's).
    pub ts: ShaderId,
    pub ms: ShaderId,
    pub fs: ShaderId,
}

/// What [`ColourState::pipeline_ahead`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Ahead {
    Refused = 0,
    Made = 1,
    /// A worker is building it; ask again.
    Building = 2,
    /// It was refused for what may pass and is between two tries ([`Refusal::Later`]); ask again.
    Later = 3,
}

impl Ahead {
    /// The byte the C ABI hands out.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// [`Refusal::ask_again`].
    pub const fn ask_again(self) -> bool {
        matches!(self, Self::Building | Self::Later)
    }
}

/// Which draws have a missing pipeline built on the spot, the game standing still for it. What the others miss a worker
/// builds, and they sit out until it is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Waits {
    /// Every one: a check looks at them all.
    #[default]
    All = 0,
    /// Those with nothing to stand in for them ([`ColourState::pipeline`]), once their program has had one: the frame is seen.
    /// A device that links its pipelines ([`PassDevice::links`]) makes any at once whose stages a worker has compiled, so
    /// there it is none.
    Bare = 1,
    /// None: the loading picture is over the frame.
    None = 2,
}

impl Waits {
    pub const fn of(v: u8) -> Self {
        match v {
            1 => Self::Bare,
            2 => Self::None,
            _ => Self::All,
        }
    }
}

/// One registered program.
pub struct ColourProg {
    serial: u32,
    pub(crate) stages: Stages,
    plan: Vec<PlanEntry>,
    pub(crate) label: String,
    /// The program of the table it is and its text's print; `None` for one of a text the table has not.
    of: Option<(Id, [u8; 32])>,
    /// Made pipelines by state; a null id is one whose refusal stands, not asked again until the program is replaced.
    /// One that is tried again ([`Refusal::Later`]) is not here: the device keeps when.
    pipes: Vec<(PipeState, PipelineId)>,
    /// A draw asked for one of them since [`ColourState::take_drawn`].
    drawn: bool,
}

impl ColourProg {
    pub fn plan(&self) -> &[PlanEntry] {
        &self.plan
    }
}

/// Every registered program on one device; replaced whole when the device is.
pub struct ColourState {
    key: usize,
    /// The last serial handed out; carried over a device change, so no handle of the old device matches.
    serial: u32,
    waits: Waits,
    progs: Vec<Option<ColourProg>>,
    /// What stays refused whichever program is made of the text, until [`Self::edge`].
    refused: Vec<(Id, [u8; 32], PipeState)>,
    /// The programs, by the bit of their [`Id`], a pipeline of which a draw found refused, their pass none the wiser.
    unheard: u64,
}

const _: () = assert!(IDS.len() <= u64::BITS as usize);

impl ColourState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, serial: 0, waits: Waits::All, progs: Vec::new(), refused: Vec::new(), unheard: 0 }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self { serial: self.serial, waits: self.waits, ..Self::fresh(key) };
        }
    }

    /// The device was destroyed: its programs and pipelines went with it.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// Which draws wait for a build from here on.
    pub fn set_waits(&mut self, waits: Waits) {
        self.waits = waits;
    }

    /// Registers a program built of `vs` and `fs` (their owner's modules) binding as `plan` says; its handle, or 0
    /// when the plan holds what the bind cannot place or a module is null.
    pub fn add(&mut self, dev: &impl PassDevice, vs: ShaderId, fs: ShaderId, plan: &[PlanEntry], label: &str) -> ProgHandle {
        self.add_with(dev, Stages { vs, fs, ..Stages::default() }, plan, label)
    }

    /// [`Self::add`] of any stages: fragments, and vertices or meshes.
    pub fn add_with(&mut self, dev: &impl PassDevice, stages: Stages, plan: &[PlanEntry], label: &str) -> ProgHandle {
        self.adopt(dev.key());
        if (stages.vs.is_null() && stages.ms.is_null()) || stages.fs.is_null() || !plan::usable(plan) {
            return 0;
        }
        self.serial = self.serial.wrapping_add(1).max(1);
        let p = ColourProg {
            serial: self.serial,
            stages,
            plan: plan.to_vec(),
            label: String::from(label),
            of: None,
            pipes: Vec::new(),
            drawn: false,
        };
        let slot = match self.progs.iter().position(Option::is_none) {
            Some(i) => {
                self.progs[i] = Some(p);
                i
            }
            None => {
                self.progs.push(Some(p));
                self.progs.len() - 1
            }
        };
        u64::from(self.serial) << 32 | slot as u64
    }

    fn slot(&self, h: ProgHandle) -> Option<usize> {
        let (slot, serial) = ((h & 0xFFFF_FFFF) as usize, (h >> 32) as u32);
        match self.progs.get(slot) {
            Some(Some(p)) if serial != 0 && p.serial == serial => Some(slot),
            _ => None,
        }
    }

    /// The program behind `h` on `dev`.
    pub fn prog(&self, dev: &impl PassDevice, h: ProgHandle) -> Option<&ColourProg> {
        if self.key != dev.key() {
            return None;
        }
        self.slot(h).and_then(|i| self.progs[i].as_ref())
    }

    /// Removes the program, destroying its pipelines. False for an unknown handle.
    pub fn remove(&mut self, dev: &impl PassDevice, h: ProgHandle) -> bool {
        if self.key != dev.key() {
            return false;
        }
        let Some(i) = self.slot(h) else { return false };
        if let Some(p) = self.progs[i].take() {
            for (_, id) in p.pipes {
                dev.drop_pipeline(id);
            }
        }
        true
    }

    /// The program's pipeline under `st` for a draw that nothing stands in for, made on first ask (`what` names it in the
    /// device's log). `None` for an unknown program, a pipeline still being built ([`Waits`]), or one the device refused: one
    /// it tries again is asked for at the next call, any other stays refused for every program of its text.
    pub fn pipeline(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str) -> Option<PipelineId> {
        let waits = self.waits;
        self.draw(dev, h, st, what, |p| waits == Waits::All || waits == Waits::Bare && p.begun() && !dev.links()).ok()
    }

    /// The same for a draw that can sit out, saying why there is none; never `Err(Ahead::Made)`.
    pub fn try_pipeline(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str) -> Result<PipelineId, Ahead> {
        let here = self.waits == Waits::All;
        self.draw(dev, h, st, what, |_| here)
    }

    /// The same for a draw to come, which this frame does not owe the screen. Cold.
    pub fn prewarm(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str) -> Ahead {
        let here = self.waits == Waits::All;
        self.ask(dev, h, st, what, |_| here).map_or_else(|a| a, |_| Ahead::Made)
    }

    /// [`Self::prewarm`] by a worker in a check too: a draw finds it once this says [`Ahead::Made`]. Cold.
    pub fn pipeline_ahead(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str) -> Ahead {
        self.ask(dev, h, st, what, |_| false).map_or_else(|a| a, |_| Ahead::Made)
    }

    /// [`Self::ask`] for a draw of this frame: one that waits for a build is counted, and a refusal it is the first to find is
    /// kept for its pass to hear.
    fn draw(
        &mut self,
        dev: &impl PassDevice,
        h: ProgHandle,
        st: &PipeState,
        what: &str,
        here: impl FnOnce(&ColourProg) -> bool,
    ) -> Result<PipelineId, Ahead> {
        if let Some(p) = self.slot(h).and_then(|i| self.progs[i].as_mut()) {
            p.drawn = true;
        }
        let known = self.refused.len();
        let got = self.ask(dev, h, st, what, here);
        if got == Err(Ahead::Building) {
            let label = self.slot(h).and_then(|i| self.progs[i].as_ref()).map_or("", |p| &p.label);
            load_builds::waits(format_args!("vk {label} {what}"));
        } else if let Some(&(id, ..)) = self.refused.get(known) {
            self.unheard |= 1 << id as u32;
        }
        got
    }

    /// The table's programs, by the bit of their [`Id`], a draw found refused since the last call: their passes are to ask for
    /// them again.
    pub fn take_unheard(&mut self, dev: &impl PassDevice) -> u64 {
        if self.key == dev.key() { core::mem::take(&mut self.unheard) } else { 0 }
    }

    /// Has a frame drawn with the program since the last call?
    pub fn take_drawn(&mut self, dev: &impl PassDevice, h: ProgHandle) -> bool {
        let slot = if self.key == dev.key() { self.slot(h) } else { None };
        slot.and_then(|i| self.progs[i].as_mut()).is_some_and(|p| core::mem::take(&mut p.drawn))
    }

    /// `new` is to take the place of `old`, which draws until this is false: the workers are asked for its pipeline under every
    /// state `old` has one for, and true is one of them still to come. One the driver refuses is not waited for. Cold.
    pub fn follow(&mut self, dev: &impl PassDevice, old: ProgHandle, new: ProgHandle) -> bool {
        let Some(p) = self.prog(dev, old) else { return false };
        let states: Vec<PipeState> = p.pipes.iter().filter(|(_, id)| !id.is_null()).map(|&(st, _)| st).collect();
        let mut waits = false;
        for st in &states {
            waits |= self.pipeline_ahead(dev, new, st, "after a content change") == Ahead::Building;
        }
        waits
    }

    /// A module or content edge, or a shader reload: the driver is asked anew for what it refused.
    pub fn edge(&mut self) {
        self.refused.clear();
    }

    /// The program's pipeline under `st`, asked of the device when it was neither made nor refused for good, and then built
    /// on the spot when `here` says so of its program, else ahead; never `Err(Ahead::Made)`.
    fn ask(
        &mut self,
        dev: &impl PassDevice,
        h: ProgHandle,
        st: &PipeState,
        what: &str,
        here: impl FnOnce(&ColourProg) -> bool,
    ) -> Result<PipelineId, Ahead> {
        let slot = if self.key == dev.key() { self.slot(h) } else { None };
        let Some(p) = slot.and_then(|i| self.progs[i].as_mut()) else { return Err(Ahead::Refused) };
        let id = match p.made(st) {
            Some(id) => id,
            None => {
                let stands = |(_, text)| self.refused.iter().any(|r| r.1 == text && r.2 == *st);
                let id = if p.of.is_some_and(stands) {
                    PipelineId::NULL
                } else {
                    let (d, label) = p.wanted(st, what);
                    match if here(p) { dev.pipeline(&d, &label) } else { dev.pipeline_ahead(&d, &label) } {
                        Err(Refusal::NotYet) => return Err(Ahead::Building),
                        Err(Refusal::Later) => return Err(Ahead::Later),
                        Ok(id) => id,
                        Err(_) => {
                            self.refused.extend(p.of.map(|(id, text)| (id, text, *st)));
                            PipelineId::NULL
                        }
                    }
                };
                p.pipes.push((*st, id));
                id
            }
        };
        if id.is_null() { Err(Ahead::Refused) } else { Ok(id) }
    }

    /// Live programs, for tests and the shim's census.
    pub fn count(&self) -> usize {
        self.progs.iter().filter(|p| p.is_some()).count()
    }
}

impl ColourProg {
    /// The pipeline under `st`, null for a refused one; `None` when it was not asked for yet.
    fn made(&self, st: &PipeState) -> Option<PipelineId> {
        self.pipes.iter().find(|(s, _)| s == st).map(|&(_, id)| id)
    }

    /// One of its pipelines was made, so the driver has been through its stages. What is built whole it may take through them
    /// again for other targets.
    fn begun(&self) -> bool {
        self.pipes.iter().any(|(_, id)| !id.is_null())
    }

    /// What to ask the device for, and its name in the device's log.
    fn wanted(&self, st: &PipeState, what: &str) -> (PipelineDescFfi, String) {
        let s = &self.stages;
        let d = PipelineDescFfi {
            vs: s.vs,
            gs: s.gs,
            ts: s.ts,
            ms: s.ms,
            fs: s.fs,
            layout: st.layout,
            topo: st.topo,
            raster: st.raster,
            depth: st.depth,
            blend: st.blend,
            targets: st.targets,
            alpha_to_coverage: st.alpha_to_coverage,
            prewarmed: st.prewarmed,
            ..PipelineDescFfi::default()
        };
        (d, alloc::format!("vk {} {what}", self.label))
    }
}

/// Registers program `h` of the table ([`crate::programs::graphics`]) with the plan of its declarations; 0 for one that is
/// not held on `dev`. Cold: once per program and device.
pub fn register(dev: &impl PassDevice, h: graphics::Handle) -> ProgHandle {
    // copied out, for the table's lock is taken alone
    let read = graphics::with(dev, h, |v| (v.of, v.shaders, declared::build(&v.declares.opaques), String::from(v.label)));
    let Some((of, [vs, fs, ts, ms, gs], plan, label)) = read else { return 0 };
    let mut s = COLOUR.lock();
    let got = s.add_with(dev, Stages { vs, gs, ts, ms, fs }, &plan, &label);
    if let Some(at) = s.slot(got)
        && let Some(p) = &mut s.progs[at]
    {
        p.of = of;
    }
    got
}

/// The lifetime owner: every colour program Rust draws, keyed by device. Lock order: this, then a pass's own
/// state, then [`crate::encoded`].
pub static COLOUR: SpinMutex<ColourState> = SpinMutex::new(ColourState::fresh(0));
