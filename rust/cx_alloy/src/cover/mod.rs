//! The alpha-to-coverage layer on Vulkan (C# `AlloyRenderer.VkCover.cs`, `CoverageLayer`): the `NWN_ALPHA_MODE 2`
//! tail (hair, foliage) drawn forward into a multisampled pair under the hardware's alpha-to-coverage, then resolved
//! over the lit frame in one pass. The run, scissored to the tail's rect:
//!
//! - the pair's colour is fast-cleared to zero and only its depth seeded from the scene (`cx_a2cseed_f`, colour
//!   writes masked), inside the pass the shim opens on the pair for the tail's batches (`world`, kind cover);
//! - the resolve (`cx_a2cres_f`) composites the covered samples over the scene colour, marks partly covered pixels
//!   in the reactive mask, and writes back the half-covered depth.
//!
//! This pass owns the pair (made at the render size and the knob's sample count, given back after
//! `IDLE_FRAMES` frames without a tail), both programs and their two pipelines (the seed's bakes the sample
//! count, which the shim also bakes into the tail's colour pipelines: [`CoverOut::samples`]). The shim keeps the
//! tail's rect (from its gather), the tail's batches and the texts. What a frame does is
//! `cx_core::alloy::pass::cover`'s.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::cover::{ARM_IDLE, ARM_SKIP, arm, cover_samples, idle_release, idle_tick};
pub use cx_core::alloy::pass::cover::{IDLE_FRAMES, SLOT_RESOLVE, SLOT_SEED, SLOTS};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::{global_always, global_info};
use cx_vk::error::{Outcome, Refusal};
use cx_vk::execute::encode::Encoder;
use cx_vk::types::{
    Access, AttachmentBlend, BlendFactor, BufferBinding, ColorAttachment, ColorMask, CompareOp, CullMode,
    DepthAttachment, DepthState, Format, ImageDescFfi, ImageId, ImageKind, ImageUse, LoadOp, PipelineDescFfi,
    PipelineId, RasterState, Rect, SamplerId, StoreOp,
};

use crate::device::{Made, PassDevice};
use crate::reflect::{Blend, Inputs, NO_ROLE, Slot, Source, UniformArena, blend_state};
use crate::{encoded, status};

/// The two programs' labels, by slot.
const LABELS: [&str; SLOTS] = ["vk a2c seed", "vk a2c resolve"];

/// What was said once: the arena refused, a draw that sat out.
const SAID_ARENA: u8 = 1;
const SAID_SKIP: u8 = 2;

/// What arms the layer for a frame, or warms it ahead (C# mirror `RustAlloyCoverArm`, 20 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CoverArm {
    /// The render size the pair is made at.
    pub w: i32,
    pub h: i32,
    /// `alloy.a2c`'s sample count, and the device's limit (`DeviceCaps.MaxSamples`).
    pub requested: i32,
    pub limit: i32,
    /// A frame capture runs (the layer neither runs nor counts an idle frame).
    pub capturing: u8,
    /// The frame gathered a coverage tail.
    pub has_tail: u8,
    /// `CoverageLayer.Armed`: the knob asks for 2x or more.
    pub knob: u8,
    pub last_try: u8,
}

/// One run's terms (C# mirror `RustAlloyCoverFrame`, 56 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CoverFrame {
    /// The scene's depth (`D32F`, single-sampled): the seed reads it, the resolve writes the half-covered depth back.
    pub depth: ImageId,
    /// The scene colour (`Rgba16F`) and the reactive mask (`R8`) the resolve lands in.
    pub hdr: ImageId,
    pub react: ImageId,
    /// Nearest, clamped: both stages fetch texels.
    pub raw: SamplerId,
    /// What a declaration with nothing to read binds (an override's extra sampler): `[2D, 3D]`.
    pub stand_in: [ImageId; 2],
    pub w: i32,
    pub h: i32,
    /// The tail's rect in the viewport, the scissor of both draws.
    pub rect: Rect,
    /// The frame's number: the uniform arena starts over on a new one.
    pub seq: u32,
    /// `alloy.a2cmask` is on (said once in the LIVE line: the hardware's coverage draws it on Vulkan).
    pub a2c_mask: u8,
    pub last_try: u8,
    pub _pad: [u8; 2],
}

/// What a call answers (C# mirror `RustAlloyCoverOut`, 24 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct CoverOut {
    /// A [`crate::status`] code: `READY` from [`CoverState::arm`] and [`CoverState::warm`]; `RECORDED` (splice
    /// `bytes`) from a record; `IDLE` when the layer does not run this frame.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: the slots to load, a bit each.
    pub need: u8,
    pub _pad: [u8; 2],
    /// The sample count the layer's pipelines are made at (0: none), on every answer: the shim bakes it into the
    /// tail's colour pipelines.
    pub samples: i32,
    /// The multisampled pair the tail draws into (`READY` from [`CoverState::arm`]).
    pub col: ImageId,
    pub dep: ImageId,
    pub bytes: i32,
    pub binds: i32,
}

/// The seed's scene depth and the resolve's multisampled pair, read nearest; anything else takes the stand-in.
fn role_of(name: &str) -> u8 {
    match name {
        "uDepth" | "uColMs" => 0,
        "uDepthMs" => 1,
        _ => NO_ROLE,
    }
}

/// The seed's pipeline: depth always written, colour masked, so the pair's colour stays fast-cleared to zero until
/// the tail's coverage touches it.
fn seed_desc(samples: i32) -> PipelineDescFfi {
    let mut d = PipelineDescFfi {
        depth: DepthState { test: 1, write: 1, compare: CompareOp::Always as u8 },
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        ..PipelineDescFfi::default()
    };
    d.targets.colors[0] = Format::Rgba16F as u8;
    d.targets.color_count = 1;
    d.targets.depth = Format::D32F as u8;
    d.targets.samples = samples;
    d.blend[0] = AttachmentBlend { masked: ColorMask::all().bits(), ..AttachmentBlend::default() };
    d
}

/// The resolve's pipeline: the covered share premultiplied over the scene colour (its alpha kept), the partial
/// share into the mask under the cover blend, and the half-covered depth where it is nearer or equal (reversed Z).
fn resolve_desc() -> PipelineDescFfi {
    let mut d = PipelineDescFfi {
        depth: DepthState { test: 1, write: 1, compare: CompareOp::GreaterEqual as u8 },
        raster: RasterState { cull: CullMode::None as u8, ..RasterState::default() },
        ..PipelineDescFfi::default()
    };
    d.targets.colors[0] = Format::Rgba16F as u8;
    d.targets.colors[1] = Format::R8 as u8;
    d.targets.color_count = 2;
    d.targets.depth = Format::D32F as u8;
    d.targets.samples = 1;
    d.blend[0] = AttachmentBlend {
        enable: 1,
        src_rgb: BlendFactor::One as u8,
        dst_rgb: BlendFactor::OneMinusSrcAlpha as u8,
        src_a: BlendFactor::Zero as u8,
        dst_a: BlendFactor::One as u8,
        ..AttachmentBlend::default()
    };
    d.blend[1] = blend_state(Blend::Cover);
    d
}

/// The layer's pair, programs and pipelines on one device.
pub struct CoverState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    refl: [Slot; SLOTS],
    seed_pipe: PipelineId,
    resolve_pipe: PipelineId,
    /// The sample count the seed's pipeline is made at; 0: not made.
    samples: i32,
    /// The multisampled pair, its size and its sample count.
    col: ImageId,
    dep: ImageId,
    w: i32,
    h: i32,
    pair_samples: i32,
    /// Idle frames counted with the pair held.
    idling: i32,
    /// Stood down on this device until a shader reload (said): the tail draws as cutouts.
    failed: bool,
    /// The build ahead of the first frame was refused; the first frame still tries once.
    ahead_failed: bool,
    /// Made only for a program an override gave a block.
    arena: UniformArena,
    /// The blocks [`Self::reads`] wrote for the frame `blocks_seq` (`Some` once it ran).
    blocks_seq: Option<u32>,
    blocks: [Option<BufferBinding>; SLOTS],
    said: u8,
    live: bool,
}

impl CoverState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            refl: [Slot::Wanted, Slot::Wanted],
            seed_pipe: PipelineId::NULL,
            resolve_pipe: PipelineId::NULL,
            samples: 0,
            col: ImageId::NULL,
            dep: ImageId::NULL,
            w: 0,
            h: 0,
            pair_samples: 0,
            idling: 0,
            failed: false,
            ahead_failed: false,
            arena: UniformArena::new(),
            blocks_seq: None,
            blocks: [None; SLOTS],
            said: 0,
            live: false,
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

    /// Loads one stage (`SLOT_SEED`, `SLOT_RESOLVE`) from the shim's reflected text: 0 or the refusal code.
    pub fn load_reflected(&mut self, dev: &impl PassDevice, slot: u8, src: &Source<'_>, last: bool) -> u8 {
        self.adopt(dev.key());
        let i = slot as usize;
        if i >= SLOTS {
            return status::BAD_SLOT;
        }
        let code = self.refl[i].load(dev, src, role_of, last);
        self.blocks_seq = None;
        code
    }

    /// The programs and their pipelines go (a shader reload, or a refusal); the pair stays.
    fn drop_pipes(&mut self, dev: &impl PassDevice) {
        for p in &mut self.refl {
            p.drop_on(dev);
        }
        dev.drop_pipeline(self.seed_pipe);
        dev.drop_pipeline(self.resolve_pipe);
        (self.seed_pipe, self.resolve_pipe, self.samples) = (PipelineId::NULL, PipelineId::NULL, 0);
        self.blocks_seq = None;
    }

    /// A shader reload: both programs are wanted again and a stand-down lifts. The pair and the arena stay.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.drop_pipes(dev);
        (self.failed, self.ahead_failed) = (false, false);
        self.said = 0;
    }

    fn release(&mut self, dev: &impl PassDevice) {
        dev.drop_image(self.col);
        dev.drop_image(self.dep);
        (self.col, self.dep) = (ImageId::NULL, ImageId::NULL);
        (self.w, self.h, self.pair_samples, self.idling) = (0, 0, 0, 0);
    }

    /// Stands the layer down on this device until a shader reload: the pair, the programs and the pipelines go, and
    /// `line` is said.
    fn stand_down(&mut self, dev: &impl PassDevice, line: &str) {
        self.release(dev);
        self.drop_pipes(dev);
        self.failed = true;
        global_always(line);
    }

    fn say(&mut self, bit: u8, line: &str) {
        if self.said & bit == 0 {
            self.said |= bit;
            global_always(line);
        }
    }

    /// The wanted programs' bits, 0 when both are loaded or refused.
    fn wanted(&self) -> u8 {
        let mut need = 0;
        for (i, p) in self.refl.iter().enumerate() {
            if p.is_wanted() {
                need |= 1 << i;
            }
        }
        need
    }

    /// Both pipelines at `samples`, made on first ask (the seed's again at a new count). `Err` when a program or a
    /// pipeline was refused (logged by `cx_vk`), for good unless it is to be asked for again ([`Refusal::ask_again`]).
    fn pipes(&mut self, dev: &impl PassDevice, samples: i32) -> Outcome<()> {
        let [seed, resolve] = &mut self.refl;
        let (Some(seed), Some(resolve)) = (seed.get(), resolve.get()) else {
            return Err(Refusal::BadArg);
        };
        if self.resolve_pipe.is_null() {
            self.resolve_pipe = resolve.pipeline(dev, &resolve_desc(), LABELS[SLOT_RESOLVE as usize])?;
        }
        if self.seed_pipe.is_null() || self.samples != samples {
            dev.drop_pipeline(self.seed_pipe);
            (self.seed_pipe, self.samples) = (PipelineId::NULL, 0);
            self.seed_pipe = seed.pipeline(dev, &seed_desc(samples), LABELS[SLOT_SEED as usize])?;
        }
        self.samples = samples;
        Ok(())
    }

    fn answer(&self, out: &mut CoverOut, status: u8) {
        *out = CoverOut { status, samples: self.samples, ..CoverOut::default() };
    }

    /// Does the tail wait for the layer this frame? `READY` with the pair (made at the render size and the knob's
    /// count, with both pipelines); `IDLE` when the frame has no tail, the knob is off or a capture runs (the pair
    /// goes after [`IDLE_FRAMES`] such frames); `NEED_PROGRAMS` for the texts; `NEED_ROOM` for the pair; `FAILED`
    /// once stood down, and the tail draws as cutouts until a shader reload, or for the frames a refused pipeline is
    /// tried again in.
    pub fn arm(&mut self, dev: &impl PassDevice, f: &CoverArm, out: &mut CoverOut) {
        self.adopt(dev.key());
        match arm(f.capturing != 0, f.has_tail != 0, f.knob != 0) {
            ARM_SKIP => return self.answer(out, status::IDLE),
            ARM_IDLE => {
                let held = !self.col.is_null();
                self.idling = idle_tick(self.idling, held);
                if idle_release(self.idling, held) {
                    self.release(dev);
                }
                return self.answer(out, status::IDLE);
            }
            _ => {}
        }
        if self.failed {
            return self.answer(out, status::FAILED);
        }
        let samples = cover_samples(f.requested, f.limit);
        if samples == 0 {
            self.stand_down(
                dev,
                &format!(
                    "AlloyRenderer: the Vulkan device takes no multisample count for the coverage layer (alloy.a2c                      {}x, device limit {}x) -- coverage parts draw as cutouts on Vulkan this session",
                    f.requested, f.limit
                ),
            );
            return self.answer(out, status::FAILED);
        }
        let need = self.wanted();
        if need != 0 {
            self.answer(out, status::NEED_PROGRAMS);
            out.need = need;
            return;
        }
        if let Err(why) = self.pipes(dev, samples) {
            if why.ask_again() {
                return self.answer(out, status::FAILED);
            }
            self.stand_down(
                dev,
                "AlloyRenderer: the Vulkan coverage layer's programs were REFUSED (logged above) -- coverage parts draw                  as cutouts on Vulkan this session",
            );
            return self.answer(out, status::FAILED);
        }
        if self.col.is_null() || (self.w, self.h, self.pair_samples) != (f.w, f.h, samples) {
            self.release(dev);
            match self.make_pair(dev, f.w, f.h, samples, f.last_try != 0) {
                Ok(()) => {}
                Err(Made::Room) => return self.answer(out, status::NEED_ROOM),
                Err(Made::Refused) => {
                    self.stand_down(
                        dev,
                        &format!(
                            "AlloyRenderer: the Vulkan coverage layer's {samples}x {}x{} pair was REFUSED (logged                              above) -- coverage parts draw as cutouts on Vulkan this session",
                            f.w, f.h
                        ),
                    );
                    return self.answer(out, status::FAILED);
                }
            }
        }
        self.idling = 0;
        self.answer(out, status::READY);
        (out.col, out.dep) = (self.col, self.dep);
    }

    /// The pair at `w` x `h` and `samples`; a refusal destroys the half made.
    fn make_pair(&mut self, dev: &impl PassDevice, w: i32, h: i32, samples: i32, last_try: bool) -> Result<(), Made> {
        let desc = |fmt: Format, target: ImageUse| ImageDescFfi {
            kind: ImageKind::Tex2D as u8,
            fmt: fmt as u8,
            usage: (ImageUse::SAMPLED | target).bits(),
            w,
            h,
            d: 1,
            mips: 1,
            layers: 1,
            samples,
        };
        let col = dev
            .image(&desc(Format::Rgba16F, ImageUse::COLOR_TARGET), "vk a2c colour", "lane wide", last_try)
            .map_err(|r| Made::of(r, last_try))?;
        let dep = match dev.image(&desc(Format::D32F, ImageUse::DEPTH_TARGET), "vk a2c depth", "lane second", last_try) {
            Ok(d) => d,
            Err(r) => {
                dev.drop_image(col);
                return Err(Made::of(r, last_try));
            }
        };
        (self.col, self.dep, self.w, self.h, self.pair_samples) = (col, dep, w, h, samples);
        let mb = i64::from(w) * i64::from(h) * i64::from(samples) * 12 / (1024 * 1024);
        global_info(&format!("AlloyRenderer: the Vulkan coverage layer is {samples}x RGBA16F + D32F at {w}x{h} ({mb} MB)"));
        Ok(())
    }

    /// Builds both pipelines ahead of the first frame with a tail (the prewarm). `READY` once made; `IDLE` when
    /// there is nothing to warm (the knob off, no count, the pair or the pipelines already made, a refusal already
    /// seen); `NEED_PROGRAMS` for the texts, which the shim loads one at a time against its deadline. A refusal
    /// drops what was made and answers `FAILED`, and the first frame still tries once.
    pub fn warm(&mut self, dev: &impl PassDevice, f: &CoverArm, out: &mut CoverOut) {
        self.adopt(dev.key());
        if self.ahead_failed || self.failed || !self.col.is_null() || !self.seed_pipe.is_null() || f.knob == 0 {
            return self.answer(out, status::IDLE);
        }
        let samples = cover_samples(f.requested, f.limit);
        if samples == 0 {
            return self.answer(out, status::IDLE);
        }
        let need = self.wanted();
        if need != 0 {
            self.answer(out, status::NEED_PROGRAMS);
            out.need = need;
            return;
        }
        if self.pipes(dev, samples).is_err() {
            self.drop_pipes(dev);
            self.ahead_failed = true;
            return self.answer(out, status::FAILED);
        }
        self.answer(out, status::READY);
    }

    /// The run's two blocks, for a program an override gave one: zeroed (the stages write nothing into them), into
    /// the arena. `Err` with the status to answer.
    fn write_blocks(&mut self, e: &mut Encoder, f: &CoverFrame) -> Result<(), u8> {
        self.blocks = [None; SLOTS];
        let [seed, resolve] = &mut self.refl;
        let (Some(seed), Some(resolve)) = (seed.get(), resolve.get()) else {
            return Err(status::FAILED);
        };
        if seed.block_bytes() == 0 && resolve.block_bytes() == 0 {
            return Ok(());
        }
        self.arena.begin(f.seq);
        for (i, p) in [seed, resolve].into_iter().enumerate() {
            self.blocks[i] = p.fill(e, &mut self.arena, |_| {}).map_err(|()| status::FAILED)?;
        }
        Ok(())
    }

    /// Records what goes ahead of the pass the shim opens on the pair (after [`Self::arm`] answered `READY`): the
    /// blocks, if a program has one, and the seed's read of the scene depth. `NEED_ROOM` for the arena; `FAILED`
    /// when it was refused or is full.
    pub fn reads(&mut self, dev: &impl PassDevice, f: &CoverFrame, out: &mut CoverOut) {
        self.adopt(dev.key());
        self.blocks_seq = None;
        if self.seed_pipe.is_null() || self.resolve_pipe.is_null() || f.depth.is_null() {
            return self.answer(out, status::FAILED);
        }
        let blocks = self.refl.iter_mut().any(|p| p.get().is_some_and(|p| p.block_bytes() > 0));
        if blocks {
            match self.arena.ensure(dev, "vk a2c blocks", f.last_try != 0) {
                Ok(()) => {}
                Err(Made::Room) => return self.answer(out, status::NEED_ROOM),
                Err(Made::Refused) => {
                    self.say(SAID_ARENA, "AlloyRenderer: the Vulkan coverage layer's uniform block was REFUSED (logged above) -- the layer does not run");
                    return self.answer(out, status::FAILED);
                }
            }
        }
        let mut wrote = Ok(());
        let recorded = encoded::record(|e| {
            wrote = self.write_blocks(e, f);
            e.read_images(&[f.depth], Access::SampledRead);
        });
        let Some(bytes) = recorded.filter(|_| wrote.is_ok()) else {
            return self.answer(out, status::FAILED);
        };
        self.blocks_seq = Some(f.seq);
        self.answer(out, status::RECORDED);
        out.bytes = bytes as i32;
    }

    /// One full-screen triangle of `slot`'s program through `pipe`; false when it sat out (it reads the engine
    /// block, which the layer has none of).
    fn draw(&mut self, e: &mut Encoder, slot: u8, pipe: PipelineId, roles: &[(ImageId, SamplerId)], f: &CoverFrame) -> bool {
        let block = self.blocks[slot as usize];
        let Some(p) = self.refl[slot as usize].get() else { return false };
        let t = Inputs { roles, stand_in: f.stand_in, fallback: f.raw, ..Inputs::default() };
        if p.bind(e, pipe, block, &t).is_ok() {
            e.draw(3, 1, 0, 0);
            return true;
        }
        false
    }

    /// Records the seed into the pass the shim opens on the pair, ahead of the tail's batches (after
    /// [`Self::reads`] this frame): the viewport, the tail's scissor, and the scene depth into every sample.
    pub fn seed(&mut self, dev: &impl PassDevice, f: &CoverFrame, out: &mut CoverOut) {
        self.adopt(dev.key());
        if self.blocks_seq != Some(f.seq) || self.seed_pipe.is_null() {
            return self.answer(out, status::FAILED);
        }
        let pipe = self.seed_pipe;
        let mut drew = false;
        let recorded = encoded::record(|e| {
            e.set_viewport(Rect { x: 0, y: 0, w: f.w, h: f.h });
            e.set_scissor(f.rect);
            drew = self.draw(e, SLOT_SEED, pipe, &[(f.depth, f.raw)], f);
        });
        self.finish(recorded, drew, out);
    }

    /// Records the resolve after the tail (after [`Self::seed`] this frame): the pair over the scene colour, the
    /// mask and the scene depth, in a pass of its own.
    pub fn resolve(&mut self, dev: &impl PassDevice, f: &CoverFrame, out: &mut CoverOut) {
        self.adopt(dev.key());
        if self.blocks_seq != Some(f.seq) || self.resolve_pipe.is_null() || f.hdr.is_null() || f.react.is_null() {
            return self.answer(out, status::FAILED);
        }
        let (pipe, col, dep) = (self.resolve_pipe, self.col, self.dep);
        let mut drew = false;
        let recorded = encoded::record(|e| {
            e.read_images(&[col, dep], Access::SampledRead);
            let at = |image| ColorAttachment { image, load: LoadOp::Load as u8, store: StoreOp::Store as u8, ..ColorAttachment::default() };
            let depth = DepthAttachment {
                image: f.depth,
                load: LoadOp::Load as u8,
                store: StoreOp::Store as u8,
                ..DepthAttachment::default()
            };
            e.begin_render_pass(&[at(f.hdr), at(f.react)], Some(depth));
            e.set_viewport(Rect { x: 0, y: 0, w: f.w, h: f.h });
            e.set_scissor(f.rect);
            drew = self.draw(e, SLOT_RESOLVE, pipe, &[(col, f.raw), (dep, f.raw)], f);
            e.end_render_pass();
        });
        self.finish(recorded, drew, out);
        if out.status == status::RECORDED && !self.live {
            self.live = true;
            global_always(&format!(
                "AlloyRenderer: the Vulkan coverage layer is LIVE -- {}x at {}x{}, depth-seeded with single-pass \
                 colour, reactive, and half-covered depth resolve{}",
                self.samples,
                f.w,
                f.h,
                if f.a2c_mask != 0 { "; alloy.a2cmask's shaped mask is not on Vulkan, the hardware's coverage draws it" } else { "" }
            ));
        }
    }

    fn finish(&mut self, recorded: Option<usize>, drew: bool, out: &mut CoverOut) {
        let Some(bytes) = recorded else {
            return self.answer(out, status::FAILED);
        };
        if !drew {
            self.say(SAID_SKIP, "AlloyRenderer: the Vulkan coverage layer NOT DRAWN -- its program reads a block the layer does not bind");
        }
        self.answer(out, status::RECORDED);
        (out.bytes, out.binds) = (bytes as i32, i32::from(drew));
    }
}

pub static COVER: SpinMutex<CoverState> = SpinMutex::new(CoverState::fresh(0));

#[cfg(test)]
mod tests;
