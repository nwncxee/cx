//! Order-independent transparency's composite on Vulkan (C# `AlloyRenderer.VkOit.cs`, `OitPass`): the weighted pair
//! the blended class accumulated goes over the scene colour once, and its coverage into the reactive mask FSR and TAA
//! read. Three shapes:
//!
//! - the fused compute composite (`cx_oitresolve_cs`), which brackets display space in registers, with the
//!   reactive mask's own full-screen draw (`cx_oitresolve_f` under `CX_OIT_REACT_ONLY`) where FSR or TAA runs;
//! - the graphics composite (`cx_oitresolve_f`) into the scene colour and the mask at once, for a frame some batch
//!   sat the pair out of, or the `/alloy oitviz` views;
//! - the blended foliage's light walk (`cx_oitfol_cs`), once per covered pixel into the accumulation, ahead of
//!   either; its block is the deferred path's (`DeferredState::foliage_block`).
//!
//! The shim keeps the pair and the foliage targets, compiles the stages (the full-screen ones as reflected programs,
//! the compute ones as SPIR-V with their reflection kept on its side), fills the foliage stage's bindings, and
//! records the display-space bracket ahead of the graphics composite when [`OitOut::display`] says so. Which shape
//! a frame takes is `cx_core::alloy::pass::oit`'s.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::light_grid::groups;
use cx_core::alloy::pass::oit::{FOLIAGE_GROUP, PATH_FUSED, PATH_GRAPHICS, PATH_NONE, composite, display, fused_eligible};
pub use cx_core::alloy::pass::oit::{SLOT_COMPOSITE, SLOT_FOLIAGE, SLOT_FOLIAGE_WAVE, SLOT_REACT, SLOT_RESOLVE, SLOTS};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{Access, Format, ImageBinding, ImageId, LoadOp, PipelineId, Rect, SamplerId};

use crate::deferred::{DeferredState, DeferredView};
use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::reflect::{Beside, Blend, Inputs, Loc, NO_ROLE, Reflected, Skip, Slot, Source, UniformArena};
use crate::{encoded, status};

/// The reflected slots (the full-screen stages) and the compute ones, each an index into its own array.
const REFLECTED: usize = 2;
const COMPUTE: usize = SLOTS - REFLECTED;

/// The compute stages' labels, by `slot - SLOT_COMPOSITE`.
const LABELS: [&str; COMPUTE] = ["vk oit resolve compute", "vk oit foliage light", "vk oit foliage light (wave)"];

/// What was said once: the graphics composite's refusal, the fused one's, a draw that sat out.
const SAID_RESOLVE: u8 = 1;
const SAID_FUSED: u8 = 2;
const SAID_SKIP: u8 = 4;

/// One composite's terms (C# mirror `RustAlloyOitFrame`, 60 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct OitFrame {
    /// The weighted pair: `Rgba16F` colour sum and weight, `R16F` revealage.
    pub accum: ImageId,
    pub reveal: ImageId,
    /// The scene colour (`Rgba16F`) the composite lands in, and the reactive mask (`R8`).
    pub hdr: ImageId,
    pub react: ImageId,
    /// Nearest, clamped: both stages fetch texels.
    pub raw: SamplerId,
    /// What a declaration with nothing to read binds (an override's extra sampler): `[2D, 3D]`.
    pub stand_in: [ImageId; 2],
    pub w: i32,
    pub h: i32,
    /// The frame's number: the uniform arena starts over on a new one.
    pub seq: u32,
    /// The fused stage's square group side, as its text was built (C# `VkHdrSpaceGroupFor`).
    pub group: i32,
    /// `OitPass.Viz`: 0 composites; 1-3 show the pair's revealage, mean colour or weight instead.
    pub viz: i32,
    /// The blended batches that sat the pair out this frame (`s.OitOut`).
    pub oit_out: i32,
    /// The pair took at least one draw this frame.
    pub drew: u8,
    /// `uBlendDepth`: the class's dense coverage lays depth and motion, so only its fringes mark the mask.
    pub blend_depth: u8,
    /// Blend in display space (`light.displayblend`, no visualiser).
    pub oit_disp: u8,
    /// FSR or TAA reads the reactive mask this frame.
    pub react_wanted: u8,
    pub last_try: u8,
    pub _pad: [u8; 3],
}

/// The blended foliage's light walk's terms (C# mirror `RustAlloyOitFoliageFrame`, 248 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FoliageFrame {
    pub view: DeferredView,
    /// The foliage's weighted albedo and normal the blended draws accumulated.
    pub albedo: ImageId,
    pub normal: ImageId,
    pub w: i32,
    pub h: i32,
    /// The lights the walk lists: the tile-light volume's live count where it runs, else the uploaded lights.
    pub lights: i32,
    /// `light.deferredtiles`, a froxel table this frame: the walk's list source with `lights`.
    pub tiles_knob: u8,
    pub table: u8,
    /// The shim filled the bindings from the wave-lockstep stage.
    pub wave: u8,
    pub _pad: u8,
}

/// What a call answers (C# mirror `RustAlloyOitOut`, 12 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct OitOut {
    /// A [`crate::status`] code: `READY` from [`OitState::arm`]; `RECORDED` (splice `bytes`) or `IDLE` from a record.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: the slots to load, a bit each.
    pub need: u8,
    /// The composite this frame took: a `cx_core::alloy::pass::oit::PATH_*`.
    pub path: u8,
    /// Where the scene colour goes into display space: a `cx_core::alloy::pass::oit::DISPLAY_*` bit set.
    pub display: u8,
    pub bytes: i32,
    pub binds: i32,
}

/// The pair's two declarations, read nearest; anything else takes the stand-in.
fn role_of(name: &str) -> u8 {
    match name {
        "uAccum" => 0,
        "uReveal" => 1,
        _ => NO_ROLE,
    }
}

/// The composite's and the mask's pipelines: into the scene colour under the reveal blend, or unblended for a
/// visualiser, with the mask beside under the cover blend.
const INTO_HDR: (u8, Blend, Blend) = (Format::Rgba16F as u8, Blend::Reveal, Blend::None);
const MASK: (u8, Blend) = (Format::R8 as u8, Blend::Cover);

/// The composite's programs on one device.
pub struct OitState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    refl: [Slot; REFLECTED],
    /// `uViz` and `uBlendDepth` per reflected program.
    at: [(Loc, Loc); REFLECTED],
    progs: [Program; COMPUTE],
    arena: UniformArena,
    /// The graphics composite's two pipelines were asked for since it loaded, and one was refused.
    resolve_checked: bool,
    resolve_failed: bool,
    /// The fused composite and the mask's pipeline were checked since they loaded, and one was refused.
    fused_checked: bool,
    fused_failed: bool,
    said: u8,
    live: bool,
    foliage_live: bool,
}

impl OitState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            refl: [Slot::Wanted, Slot::Wanted],
            at: [(Loc::NONE, Loc::NONE); REFLECTED],
            progs: [Program::Wanted; COMPUTE],
            arena: UniformArena::new(),
            resolve_checked: false,
            resolve_failed: false,
            fused_checked: false,
            fused_failed: false,
            said: 0,
            live: false,
            foliage_live: false,
        }
    }

    /// A different device: the ids held belong to the old one, so start over without destroying them.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held on it is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// Loads one full-screen stage (`SLOT_RESOLVE`, `SLOT_REACT`) from the shim's reflected text: 0 or the refusal code.
    pub fn load_reflected(&mut self, dev: &impl PassDevice, slot: u8, src: &Source<'_>, last: bool) -> u8 {
        self.adopt(dev.key());
        let i = slot as usize;
        if i >= REFLECTED {
            return status::BAD_SLOT;
        }
        let code = self.refl[i].load(dev, src, role_of, last);
        self.at[i] = self.refl[i].get().map_or((Loc::NONE, Loc::NONE), |p| (p.loc("uViz"), p.loc("uBlendDepth")));
        if slot == SLOT_RESOLVE {
            self.resolve_checked = false;
        } else {
            self.fused_checked = false;
        }
        code
    }

    /// Loads one compute stage (`SLOT_COMPOSITE`, `SLOT_FOLIAGE`, `SLOT_FOLIAGE_WAVE`) from the shim's SPIR-V; empty
    /// `a` is the shim's refusal. 0 or the refusal code; one that is not `last` leaves the slot wanted.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        let Some(i) = (slot as usize).checked_sub(REFLECTED).filter(|&i| i < COMPUTE) else {
            return status::BAD_SLOT;
        };
        let p = &mut self.progs[i];
        let code = crate::device::load_program(dev, p, ProgramKind::Compute, a, b, LABELS[i]);
        if code != 0 && !last {
            *p = Program::Wanted;
        }
        if slot == SLOT_COMPOSITE {
            self.fused_checked = false;
        }
        code
    }

    /// A shader reload: every stage is wanted again and a refusal lifts. The arena stays.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.refl {
            p.drop_on(dev);
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.at = [(Loc::NONE, Loc::NONE); REFLECTED];
        (self.resolve_checked, self.resolve_failed, self.fused_checked, self.fused_failed) = (false, false, false, false);
        self.said = 0;
    }

    fn say(&mut self, bit: u8, line: &str) {
        if self.said & bit == 0 {
            self.said |= bit;
            global_always(line);
        }
    }

    /// Can the blended class go through the pair this session? `READY` once the graphics composite and both its
    /// pipelines are made; `NEED_PROGRAMS` for its text; `IDLE` while the device builds a refused pipeline again (the
    /// class draws in its route's order, and the next frame asks again); `FAILED` (said once) when any was refused for
    /// good, and the class draws in its route's order until a shader reload.
    pub fn arm(&mut self, dev: &impl PassDevice, out: &mut OitOut) {
        *out = OitOut::default();
        self.adopt(dev.key());
        let i = SLOT_RESOLVE as usize;
        if self.refl[i].is_wanted() {
            out.status = status::NEED_PROGRAMS;
            out.need = 1 << SLOT_RESOLVE;
            return;
        }
        if !self.resolve_checked {
            let made = match self.refl[i].get() {
                Some(p) => {
                    let (fmt, reveal, plain) = INTO_HDR;
                    p.pipe_beside(dev, fmt, reveal, Some(MASK)).and_then(|_| p.pipe_beside(dev, fmt, plain, Some(MASK)))
                }
                None => Err(Skip::NoPipeline),
            };
            if made == Err(Skip::NotYet) {
                out.status = status::IDLE;
                return;
            }
            self.resolve_checked = true;
            self.resolve_failed = made.is_err();
        }
        if self.resolve_failed {
            self.say(
                SAID_RESOLVE,
                "AlloyRenderer: the Vulkan OIT resolve was REFUSED (logged above) -- the blended class draws in its \
                 route's order on Vulkan this session, which is not back to front",
            );
            out.status = status::FAILED;
            return;
        }
        out.status = status::READY;
    }

    /// The fused composite's two stages, when both loaded: whether they and the mask's pipeline are made. A refusal
    /// (said once) falls the frames back to the graphics composite until a shader reload; a pipeline the device builds
    /// again, this frame alone.
    fn fused_ready(&mut self, dev: &impl PassDevice) -> bool {
        if !self.fused_checked {
            let cs = self.progs[0].id().is_some();
            let react = match self.refl[SLOT_REACT as usize].get() {
                Some(p) => p.pipe(dev, MASK.0, MASK.1),
                None => Err(Skip::NoPipeline),
            };
            if cs && react == Err(Skip::NotYet) {
                return false;
            }
            self.fused_checked = true;
            self.fused_failed = !(cs && react.is_ok());
            if self.fused_failed {
                self.say(
                    SAID_FUSED,
                    "AlloyRenderer: the Vulkan fused OIT compute resolve was REFUSED (logged above) -- falling back to \
                     the display-bracket graphics resolve",
                );
            }
        }
        !self.fused_failed
    }

    /// Records the frame's composite into the shared encoder (after [`Self::arm`] answered `READY`). `IDLE` when
    /// nothing drew and no visualiser shows the pair; `NEED_PROGRAMS` for the fused stages; `NEED_ROOM` for the
    /// arena; `FAILED` when the arena or the graphics composite was refused, or the frame is malformed. `path` and
    /// `display` say what was taken, also on `IDLE`.
    pub fn resolve(&mut self, dev: &impl PassDevice, f: &OitFrame, out: &mut OitOut) {
        *out = OitOut::default();
        self.adopt(dev.key());
        let (drew, oit_disp) = (f.drew != 0, f.oit_disp != 0);
        if composite(drew, f.oit_out, f.viz, false) == PATH_NONE {
            out.status = status::IDLE;
            out.display = display(PATH_NONE, oit_disp, drew, f.oit_out);
            return;
        }
        if f.accum.is_null() || f.reveal.is_null() || f.hdr.is_null() || f.react.is_null() || f.w <= 0 || f.h <= 0 {
            out.status = status::FAILED;
            return;
        }
        let mut fused_ok = false;
        if fused_eligible(drew, f.oit_out, f.viz) && !self.fused_failed && f.group > 0 {
            let mut need = 0;
            if self.progs[0] == Program::Wanted {
                need |= 1 << SLOT_COMPOSITE;
            }
            if self.refl[SLOT_REACT as usize].is_wanted() {
                need |= 1 << SLOT_REACT;
            }
            if need != 0 {
                out.status = status::NEED_PROGRAMS;
                out.need = need;
                return;
            }
            fused_ok = self.fused_ready(dev);
        }
        let path = composite(drew, f.oit_out, f.viz, fused_ok);
        if path == PATH_GRAPHICS && (self.resolve_failed || !self.resolve_checked) {
            out.status = status::FAILED;
            return;
        }
        match self.arena.ensure(dev, "vk oit blocks", f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                global_always("AlloyRenderer: the Vulkan OIT's uniform block was REFUSED (logged above) -- the pair is not composited");
                out.status = status::FAILED;
                return;
            }
        }
        self.arena.begin(f.seq);
        // the fused path was taken only with the stage ready
        let cs = self.progs[0].id().unwrap_or(PipelineId::NULL);
        let (refl, at, arena) = (&mut self.refl, self.at, &mut self.arena);
        let roles = [(f.accum, f.raw), (f.reveal, f.raw)];
        let t = Inputs { roles: &roles, stand_in: f.stand_in, fallback: f.raw, ..Inputs::default() };
        let rect = Rect { x: 0, y: 0, w: f.w, h: f.h };
        let mut binds = 0;
        let mut skipped = false;
        let recorded = encoded::record(|e| {
            e.read_images(&[f.accum, f.reveal], Access::SampledRead);
            if path == PATH_FUSED {
                let sampled = [
                    ImageBinding { slot: 0, image: f.accum, sampler: f.raw, mip: 0 },
                    ImageBinding { slot: 1, image: f.reveal, sampler: f.raw, mip: 0 },
                ];
                let storage = [ImageBinding { slot: 0, image: f.hdr, ..ImageBinding::default() }];
                e.set_pipeline(cs);
                e.bind_set(0, &Bindings { uniforms: &[], storage: &[], sampled: &sampled, storage_images: &storage });
                e.push_constants(0, &i32::from(oit_disp).to_le_bytes());
                e.dispatch(groups(f.w, f.group), groups(f.h, f.group), 1);
                binds += 1;
                if f.react_wanted == 0 {
                    return;
                }
                let Some(p) = refl[SLOT_REACT as usize].get() else { return };
                skipped = !draw(dev, e, p, at[SLOT_REACT as usize], arena, f, f.react, MASK.0, MASK.1, rect, &t, &mut binds);
            } else {
                let Some(p) = refl[SLOT_RESOLVE as usize].get() else { return };
                let (fmt, reveal, plain) = INTO_HDR;
                let blend = if f.viz == 0 { reveal } else { plain };
                let t = Inputs { beside: Some(Beside { image: f.react, fmt: MASK.0, blend: MASK.1 }), ..t };
                skipped = !draw(dev, e, p, at[SLOT_RESOLVE as usize], arena, f, f.hdr, fmt, blend, rect, &t, &mut binds);
            }
        });
        let Some(bytes) = recorded else {
            out.status = status::FAILED;
            return;
        };
        if skipped {
            self.say(SAID_SKIP, "AlloyRenderer: the Vulkan OIT composite NOT DRAWN -- its pipeline or its uniform block was refused");
        }
        if !self.live {
            self.live = true;
            global_always(&format!(
                "AlloyRenderer: the Vulkan OIT is LIVE at {}x{} -- the blended class unsorted into the weighted pair, \
                 composited once; {} batch(es) sat it out and drew after, then the class's depth",
                f.w, f.h, f.oit_out
            ));
        }
        *out = OitOut {
            status: status::RECORDED,
            need: 0,
            path,
            display: display(path, oit_disp, drew, f.oit_out),
            bytes: bytes as i32,
            binds,
        };
    }

    /// Records the blended foliage's light walk over the shim's bindings `set` (filled from the stage `f.wave`
    /// names), with the deferred block it reads written first. `IDLE` for an empty view; `NEED_PROGRAMS` for the
    /// stage; `FAILED` when the stage was refused or no block was made.
    pub fn foliage(&mut self, dev: &impl PassDevice, d: &DeferredState, f: &FoliageFrame, set: &Bindings<'_>, out: &mut OitOut) {
        *out = OitOut::default();
        self.adopt(dev.key());
        if f.w <= 0 || f.h <= 0 {
            out.status = status::IDLE;
            return;
        }
        let slot = if f.wave != 0 { SLOT_FOLIAGE_WAVE } else { SLOT_FOLIAGE };
        let p = match self.progs[(slot as usize) - REFLECTED] {
            Program::Ready(p) => p,
            Program::Wanted => {
                out.status = status::NEED_PROGRAMS;
                out.need = 1 << slot;
                return;
            }
            Program::Refused => {
                out.status = status::FAILED;
                return;
            }
        };
        let mut wrote = false;
        let recorded = encoded::record(|e| {
            wrote = d.foliage_block(dev, e, &f.view, f.lights, f.tiles_knob != 0, f.table != 0);
            if !wrote {
                return;
            }
            e.read_images(&[f.albedo, f.normal], Access::SampledRead);
            e.set_pipeline(p);
            e.bind_set(0, set);
            e.dispatch(groups(f.w, FOLIAGE_GROUP), groups(f.h, FOLIAGE_GROUP), 1);
        });
        let Some(bytes) = recorded.filter(|_| wrote) else {
            out.status = status::FAILED;
            return;
        };
        if !self.foliage_live {
            self.foliage_live = true;
            global_always(&format!("AlloyRenderer: deferred OIT foliage lighting is LIVE at {}x{} (light.oitfoliage)", f.w, f.h));
        }
        *out = OitOut { status: status::RECORDED, bytes: bytes as i32, binds: 1, ..OitOut::default() };
    }
}

/// One full-screen draw of `p` into `into`, its `uViz` and `uBlendDepth` from `f`; false when it sat out.
#[allow(clippy::too_many_arguments)]
fn draw(
    dev: &impl PassDevice,
    e: &mut Encoder,
    p: &mut Reflected,
    (viz, blend_depth): (Loc, Loc),
    arena: &mut UniformArena,
    f: &OitFrame,
    into: ImageId,
    fmt: u8,
    blend: Blend,
    rect: Rect,
    t: &Inputs<'_>,
    binds: &mut i32,
) -> bool {
    let Ok(block) = p.fill(e, arena, |b| {
        b.i32(viz, f.viz);
        b.i32(blend_depth, i32::from(f.blend_depth));
    }) else {
        return false;
    };
    match p.draw(dev, e, into, fmt, blend, LoadOp::Load, rect, block, t) {
        Ok(n) => {
            *binds += n;
            true
        }
        Err(_) => false,
    }
}

pub static OIT: SpinMutex<OitState> = SpinMutex::new(OitState::fresh(0));

#[cfg(test)]
mod tests;
