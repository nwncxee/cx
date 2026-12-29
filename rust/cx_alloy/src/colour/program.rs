//! The colour programs Rust draws with, and the pipelines made of them.
//!
//! A colour program's texts and modules are [`crate::programs::graphics`]'s; the shim fills its loose block (`VkProg`). It has the program registered here once, cold ([`register`]),
//! and gets a [`ProgHandle`]. From then a Rust pass asks for the
//! program's pipeline under a [`PipeState`] (the vertex format, the targets, blend, depth and raster state: its
//! variant and draw state), made on first ask and kept until the program is removed. Freeing the program
//! (`VkProgFree`) removes it, destroying its pipelines; the modules stay
//! that table's, which frees them after.

use alloc::string::String;
use alloc::vec::Vec;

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
    /// A worker is building it, or it was refused for what may pass and is tried again; ask again.
    Building = 2,
}

impl Ahead {
    /// The byte the C ABI hands out.
    pub const fn code(self) -> u8 {
        self as u8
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
    /// Those with nothing to stand in for them ([`ColourState::pipeline`]), once the driver has been through their program's
    /// stages, which takes it seconds: the frame is seen.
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
    /// Made pipelines by state; a null id is one whose refusal stands, not asked again until the program is replaced.
    /// One that is tried again ([`Refusal::NotYet`]) is not here: the device keeps when.
    pipes: Vec<(PipeState, PipelineId)>,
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
}

impl ColourState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, serial: 0, waits: Waits::All, progs: Vec::new() }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self { key, progs: Vec::new(), ..*self };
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
            pipes: Vec::new(),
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
    /// it tries again is asked for at the next call, any other stays refused for this program.
    pub fn pipeline(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str) -> Option<PipelineId> {
        let here = match self.waits {
            Waits::All => true,
            Waits::Bare => self.slot(h).and_then(|i| self.progs[i].as_ref()).is_some_and(ColourProg::begun),
            Waits::None => false,
        };
        self.draw(dev, h, st, what, here).ok()
    }

    /// The same for a draw that can sit out, saying why there is none: [`Ahead::Building`] for one being built or tried
    /// again, else [`Ahead::Refused`].
    pub fn try_pipeline(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str) -> Result<PipelineId, Ahead> {
        self.draw(dev, h, st, what, self.waits == Waits::All)
    }

    /// The same for a draw to come, which this frame does not owe the screen. Cold.
    pub fn prewarm(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str) -> Ahead {
        self.ask(dev, h, st, what, self.waits == Waits::All).map_or_else(|a| a, |_| Ahead::Made)
    }

    /// [`Self::prewarm`] by a worker in a check too: a draw finds it once this says [`Ahead::Made`]. Cold.
    pub fn pipeline_ahead(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str) -> Ahead {
        self.ask(dev, h, st, what, false).map_or_else(|a| a, |_| Ahead::Made)
    }

    /// [`Self::ask`] for a draw of this frame, which counts among what sits it out.
    fn draw(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str, here: bool) -> Result<PipelineId, Ahead> {
        let got = self.ask(dev, h, st, what, here);
        if got == Err(Ahead::Building) {
            load_builds::waits();
        }
        got
    }

    /// The program's pipeline under `st`, asked of the device when it was neither made nor refused for good, and built
    /// `here` or by a worker; never `Err(Ahead::Made)`.
    fn ask(&mut self, dev: &impl PassDevice, h: ProgHandle, st: &PipeState, what: &str, here: bool) -> Result<PipelineId, Ahead> {
        let slot = if self.key == dev.key() { self.slot(h) } else { None };
        let Some(p) = slot.and_then(|i| self.progs[i].as_mut()) else { return Err(Ahead::Refused) };
        let id = match p.made(st) {
            Some(id) => id,
            None => {
                let (d, label) = p.wanted(st, what);
                let id = match if here { dev.pipeline(&d, &label) } else { dev.pipeline_ahead(&d, &label) } {
                    Err(Refusal::NotYet) => return Err(Ahead::Building),
                    got => got.unwrap_or(PipelineId::NULL),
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

    /// The driver has been through its stages, for a pipeline that was made: another takes it next to no time.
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
    let read = graphics::with(dev, h, |v| (v.shaders, declared::build(&v.declares.opaques), String::from(v.label)));
    let Some(([vs, fs, ts, ms, gs], plan, label)) = read else { return 0 };
    COLOUR.lock().add_with(dev, Stages { vs, gs, ts, ms, fs }, &plan, &label)
}

/// The lifetime owner: every colour program Rust draws, keyed by device. Lock order: this, then a pass's own
/// state, then [`crate::encoded`].
pub static COLOUR: SpinMutex<ColourState> = SpinMutex::new(ColourState::fresh(0));
