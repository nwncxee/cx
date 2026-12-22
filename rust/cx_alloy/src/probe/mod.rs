//! The area's IBL probe on Vulkan (`EnvProbe`): the two cubes, the face depth and the SH9 block, the three
//! compute stages that turn a capture into what the lit stages read, and their recording. The shim
//! (`managed/Alloy/AlloyRenderer.VkProbe.cs`) keeps the capture's policy and its face draws -- the opaque set and
//! the dome drawn six times into [`ProbeView::cap`] at [`ProbeView::depth`] -- and compiles the stages Rust
//! asks for, reflecting each one's set 0 into a [`ProbeLayout`]; this file makes the targets, holds the pipelines
//! and records the filter after the faces: the box chain down the capture, the GGX levels into the published cube
//! and the SH9 projection into the block, then the cube handed to the stages that sample it.
//!
//! Decisions that are integers live in `cx_core::alloy::pass::probe` (Verus).

use cx_core::alloy::pass::probe::{SH_BYTES, SLOT_BOX, SLOT_GGX, SLOT_SH, SLOTS, box_level, chain_groups, mips_of};
use cx_core::alloy::pass::sky_view::{BLOCK_CAP, block_fits, member_fits};
use cx_core::graphics::vk::glsl::types::{
    BIND_SAMPLED, BIND_STORAGE_BLOCK, BIND_STORAGE_IMAGE, BIND_UNIFORM_BLOCK, GLSL_LOOSE_BINDING as LOOSE,
    GLSL_PUSH_TAIL_AT,
};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::error::Refusal;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    Access, BufferBinding, BufferDescFfi, BufferId, BufferUse, Filter, Format, ImageBinding, ImageDescFfi, ImageId,
    ImageKind, ImageUse, MemoryKind, MipMode, SAMPLER_UNSET, SamplerDescFfi, SamplerId, Wrap,
};

use bytemuck::{Pod, Zeroable};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::programs::dispatch::{Offer, note};
use crate::{encoded, status};

/// The stages' labels, by slot (C# `PipeFeatures.Probe` and what each one is).
const LABELS: [&str; SLOTS as usize] = ["vk probe box chain", "vk probe GGX prefilter", "vk probe SH9 projection"];
const BLOCK: usize = BLOCK_CAP as usize;

/// [`ProbeState::follow`]'s bits: the published cube lost its contents (the capture is revoked), and the capture
/// in progress is cancelled (either cube lost them).
pub const FOLLOW_REVOKE: u8 = 1;
pub const FOLLOW_CANCEL: u8 = 2;

/// What one compiled stage declares in set 0 (C# mirror `RustAlloyProbeLayout`): its loose block's size and
/// `uOrigin`'s byte offset in it (-1 = not declared), the block's binding, and the bindings of every other
/// uniform block, sampled image, storage image and storage block. A count past its array makes the pass refuse
/// the stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct ProbeLayout {
    /// The loose block's bytes, rounded to 16; 0 = none.
    pub block_bytes: i32,
    /// `uOrigin` (vec3): where the capture stood, which the projection writes into the SH9 block.
    pub at_origin: i32,
    /// The loose block's binding (C# `UboSlots.Loose`), -1 when the stage declares none.
    pub loose_slot: i32,
    /// Uniform blocks bound to the frame's zero buffer.
    pub zero_n: i32,
    pub zero_slots: [u32; 4],
    /// Sampled images: each takes the capture, trilinear.
    pub sampled_n: i32,
    pub sampled_slots: [u32; 2],
    /// Storage images: the box chain's level written (binding 0) and read (any other); the prefilter's level of
    /// the published cube.
    pub storage_n: i32,
    pub storage_slots: [u32; 2],
    /// Storage blocks: each takes the SH9 block.
    pub buffer_n: i32,
    pub buffer_slots: [u32; 2],
}

impl ProbeLayout {
    /// What `o`'s stage declares, counted as [`crate::sky_view::SkyLayout::of`].
    pub fn of(o: &Offer) -> Self {
        let at_origin = o.layout.offset(o.declares, "uOrigin");
        let mut l = Self { block_bytes: o.layout.bytes, at_origin, ..Self::NONE };
        for d in o.declares.opaques.iter().filter(|d| d.set == 0) {
            match d.kind {
                BIND_UNIFORM_BLOCK if d.binding == LOOSE => l.loose_slot = LOOSE as i32,
                BIND_UNIFORM_BLOCK => note(&mut l.zero_slots, &mut l.zero_n, d.binding),
                BIND_SAMPLED => note(&mut l.sampled_slots, &mut l.sampled_n, d.binding),
                BIND_STORAGE_IMAGE => note(&mut l.storage_slots, &mut l.storage_n, d.binding),
                BIND_STORAGE_BLOCK => note(&mut l.buffer_slots, &mut l.buffer_n, d.binding),
                _ => {}
            }
        }
        l
    }

    const NONE: Self = Self {
        block_bytes: 0,
        at_origin: -1,
        loose_slot: -1,
        zero_n: 0,
        zero_slots: [0; 4],
        sampled_n: 0,
        sampled_slots: [0; 2],
        storage_n: 0,
        storage_slots: [0; 2],
        buffer_n: 0,
        buffer_slots: [0; 2],
    };

    /// Can the pass fill and bind it: the counts within the arrays, a block it can upload, and `uOrigin` whole
    /// inside it.
    pub fn usable(&self) -> bool {
        let b = self.block_bytes;
        (0..=4).contains(&self.zero_n)
            && (0..=2).contains(&self.sampled_n)
            && (0..=2).contains(&self.storage_n)
            && (0..=2).contains(&self.buffer_n)
            && block_fits(b)
            && (self.loose_slot < 0 || b > 0)
            && (self.at_origin < 0 || member_fits(self.at_origin, 12, b))
    }
}

/// One filter's inputs (C# mirror `RustAlloyProbeFrame`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct ProbeFrame {
    /// Where the capture stood: the SH9 block's `uShAt`.
    pub origin: [f32; 3],
    /// The colour frame's zero uniform buffer, for a stage's other blocks.
    pub zero_ubo: BufferId,
}

/// What an ensure or a filter answers (C# mirror `RustAlloyProbeOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct ProbeOut {
    /// A [`crate::status`] code.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: one bit per wanted slot.
    pub need: u8,
    pub _pad: [u8; 2],
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`, and the sets bound.
    pub bytes: i32,
    pub binds: i32,
}

/// What the shim's capture and every stage that samples the probe read (C# mirror `RustAlloyProbeView`): null
/// ids until made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct ProbeView {
    /// The capture with its box chain; the prefiltered cube the lit stages sample; the face depth.
    pub cap: ImageId,
    pub tex: ImageId,
    pub depth: ImageId,
    /// The SH9 block, [`SH_BYTES`] long.
    pub sh: BufferId,
    /// The cube's trilinear sampler.
    pub smp: SamplerId,
    pub size: i32,
    pub mips: i32,
    /// A stage or target was refused: no probe on this device until a shader reload.
    pub failed: u8,
    pub _pad: [u8; 3],
}

/// The two cubes' move-backs as last seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProbeTrack {
    pub tex_seen: i32,
    pub cap_seen: i32,
}

impl ProbeTrack {
    /// [`FOLLOW_REVOKE`] | [`FOLLOW_CANCEL`] when `tex` moved back to device memory since the last follow,
    /// [`FOLLOW_CANCEL`] when `cap` did: a cube that moved back holds nothing.
    pub fn follow(&mut self, dev: &impl PassDevice, tex: ImageId, cap: ImageId) -> u8 {
        let mut bits = 0;
        if !tex.is_null() && dev.moved_back(&mut self.tex_seen, &[tex]) {
            bits |= FOLLOW_REVOKE | FOLLOW_CANCEL;
        }
        if !cap.is_null() && dev.moved_back(&mut self.cap_seen, &[cap]) {
            bits |= FOLLOW_CANCEL;
        }
        bits
    }
}

/// Everything the probe holds on one device; replaced whole when the device is.
pub struct ProbeState {
    key: usize,
    progs: [Program; SLOTS as usize],
    layouts: [ProbeLayout; SLOTS as usize],
    size: i32,
    mips: i32,
    cap: ImageId,
    tex: ImageId,
    depth: ImageId,
    sh: BufferId,
    block: BufferId,
    smp: SamplerId,
    track: ProbeTrack,
    failed: bool,
    live: bool,
}

impl ProbeState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [Program::Wanted; SLOTS as usize],
            layouts: [ProbeLayout::NONE; SLOTS as usize],
            size: 0,
            mips: 0,
            cap: ImageId(0),
            tex: ImageId(0),
            depth: ImageId(0),
            sh: BufferId(0),
            block: BufferId(0),
            smp: SamplerId(0),
            track: ProbeTrack { tex_seen: 0, cap_seen: 0 },
            failed: false,
            live: false,
        }
    }

    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            *self = Self::fresh(0);
        }
    }

    /// Loads `slot` from the shim's SPIR-V and the layout it reflected. `last`: the shim has no other text to
    /// try (an override that failed falls back to the embedded stage first), so a refusal stands the probe down at
    /// the next ensure. 0, a refusal code, or [`status::BAD_SLOT`].
    pub fn load_program(
        &mut self,
        dev: &impl PassDevice,
        slot: u8,
        spirv: &[u8],
        layout: &ProbeLayout,
        last: bool,
    ) -> u8 {
        self.adopt(dev.key());
        if slot >= SLOTS {
            return status::BAD_SLOT;
        }
        let s = slot as usize;
        let code = if layout.usable() {
            crate::device::load_program(dev, &mut self.progs[s], ProgramKind::Compute, spirv, &[], LABELS[s])
        } else {
            self.progs[s].drop_on(dev);
            self.progs[s] = Program::Refused;
            global_always(&alloc::format!(
                "AlloyRenderer: {} declares a loose block of {} bytes or bindings the probe cannot fill",
                LABELS[s],
                layout.block_bytes
            ));
            Refusal::BadArg.code()
        };
        if code == 0 {
            self.layouts[s] = *layout;
        } else if !last {
            self.progs[s] = Program::Wanted;
        }
        code
    }

    /// Drops the pipelines (a shader reload) and lifts a stand-down, keeping the cubes and the SH9 block.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.failed = false;
    }

    /// A stage or target refused: the pipelines go and the probe sits out until a shader reload, said once.
    fn stand_down(&mut self, dev: &impl PassDevice) {
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.failed = true;
        global_always(
            "AlloyRenderer: a Vulkan environment probe stage or target was REFUSED (logged above) -- no IBL probe on \
             Vulkan this session (Alloy parts keep direct lighting only)",
        );
    }

    /// The three stages, then the two cubes of `size` (latched at the first make on the device), the face depth,
    /// the SH9 block, the projection's block and the sampler. Answers [`status::READY`], what the shim does first
    /// ([`status::NEED_PROGRAMS`], [`status::NEED_ROOM`]), or [`status::FAILED`].
    pub fn ensure(&mut self, dev: &impl PassDevice, size: i32, last_try: bool, out: &mut ProbeOut) {
        *out = ProbeOut::default();
        self.adopt(dev.key());
        if self.failed {
            out.status = status::FAILED;
            return;
        }
        if self.progs.iter().any(|p| *p == Program::Refused) {
            self.stand_down(dev);
            out.status = status::FAILED;
            return;
        }
        let need = self
            .progs
            .iter()
            .enumerate()
            .fold(0u8, |n, (i, p)| if *p == Program::Wanted { n | 1 << i } else { n });
        if need != 0 {
            out.status = status::NEED_PROGRAMS;
            out.need = need;
            return;
        }
        if self.cap.is_null() && self.tex.is_null() {
            self.size = if size < 1 { 1 } else { size };
            self.mips = mips_of(self.size);
        }
        match self.targets(dev, last_try) {
            Ok(()) => out.status = status::READY,
            Err(Made::Room) => out.status = status::NEED_ROOM,
            Err(Made::Refused) => {
                self.stand_down(dev);
                out.status = status::FAILED;
            }
        }
    }

    fn targets(&mut self, dev: &impl PassDevice, last_try: bool) -> Result<(), Made> {
        let cube = |usage: ImageUse| ImageDescFfi {
            kind: ImageKind::Cube as u8,
            fmt: Format::Rgba16F as u8,
            usage: usage.bits(),
            w: self.size,
            h: self.size,
            d: 1,
            mips: self.mips,
            layers: 1,
            samples: 1,
        };
        let face = ImageUse::SAMPLED | ImageUse::STORAGE;
        if self.cap.is_null() {
            let d = cube(face | ImageUse::COLOR_TARGET);
            self.cap = dev.image(&d, "vk probe capture", "", last_try).map_err(|r| Made::of(r, last_try))?;
        }
        if self.tex.is_null() {
            // a copy source so the probe's golden reads what the filter published; it is no colour target, so no
            // framebuffer compression rides on its usage
            let d = cube(face | ImageUse::COPY_SRC);
            self.tex = dev.image(&d, "vk probe", "", last_try).map_err(|r| Made::of(r, last_try))?;
        }
        if self.depth.is_null() {
            let d = ImageDescFfi {
                kind: ImageKind::Tex2D as u8,
                fmt: Format::D32F as u8,
                usage: ImageUse::DEPTH_TARGET.bits(),
                w: self.size,
                h: self.size,
                d: 1,
                mips: 1,
                layers: 1,
                samples: 1,
            };
            self.depth = dev.image(&d, "vk probe depth", "", last_try).map_err(|r| Made::of(r, last_try))?;
        }
        if self.sh.is_null() {
            let d = BufferDescFfi {
                bytes: SH_BYTES as i64,
                // a copy source, as the published cube is, for the probe's golden
                usage: (BufferUse::STORAGE | BufferUse::UNIFORM | BufferUse::COPY_SRC).bits(),
                memory: MemoryKind::Device as u8,
                ..BufferDescFfi::default()
            };
            self.sh = dev.buffer(&d, "vk probe sh9", last_try).map_err(|r| Made::of(r, last_try))?;
        }
        if self.block.is_null() {
            let d = BufferDescFfi {
                bytes: BLOCK as i64,
                usage: BufferUse::UNIFORM.bits(),
                memory: MemoryKind::Upload as u8,
                ..BufferDescFfi::default()
            };
            self.block = dev.buffer(&d, "vk probe block", last_try).map_err(|r| Made::of(r, last_try))?;
        }
        if self.smp.is_null() {
            let d = SamplerDescFfi {
                min: Filter::Linear as u8,
                mag: Filter::Linear as u8,
                mip: MipMode::Linear as u8,
                wrap: Wrap::Clamp as u8,
                compare: SAMPLER_UNSET,
                wrap_t: SAMPLER_UNSET,
                aniso: 1.0,
                ..SamplerDescFfi::default()
            };
            self.smp = dev.sampler(&d).map_err(|r| Made::of(r, last_try))?;
        }
        Ok(())
    }

    /// The filter over the faces the shim drew into the capture, recorded into the shared encoder for the shim to
    /// splice in after them: the box chain, each GGX level into the published cube, the SH9 projection of `f`'s
    /// origin, then the cube handed over to sampling. [`status::FAILED`] before an [`Self::ensure`] that answered
    /// ready.
    pub fn filter(&mut self, dev: &impl PassDevice, f: &ProbeFrame, out: &mut ProbeOut) {
        *out = ProbeOut::default();
        self.adopt(dev.key());
        let (Some(bx), Some(ggx), Some(proj)) = (self.progs[0].id(), self.progs[1].id(), self.progs[2].id()) else {
            out.status = status::FAILED;
            return;
        };
        if self.failed || self.cap.is_null() || self.tex.is_null() || self.sh.is_null() || self.block.is_null() {
            out.status = status::FAILED;
            return;
        }
        let l = self.layouts[SLOT_SH as usize];
        let mut block = [0u8; BLOCK];
        if l.at_origin >= 0 {
            let at = l.at_origin as usize;
            block[at..at + 12].copy_from_slice(bytemuck::bytes_of(&f.origin));
        }
        let n = l.block_bytes as usize;
        let (size, mips, tex) = (self.size, self.mips, self.tex);
        let me = &*self;
        let bytes = encoded::record(|e| {
            if l.loose_slot >= 0 && n > 0 {
                e.update_buffer(me.block, 0, &block[..n]);
            }
            e.set_pipeline(bx);
            for mip in 1..mips {
                me.bind(e, SLOT_BOX, mip, f.zero_ubo);
                let g = chain_groups(size, mip);
                e.dispatch(g, g, 6);
            }
            e.set_pipeline(ggx);
            for mip in 0..mips {
                me.bind(e, SLOT_GGX, mip, f.zero_ubo);
                e.push_constants(GLSL_PUSH_TAIL_AT, &mip.to_ne_bytes());
                let g = chain_groups(size, mip);
                e.dispatch(g, g, 6);
            }
            e.set_pipeline(proj);
            me.bind(e, SLOT_SH, 0, f.zero_ubo);
            e.dispatch(1, 1, 1);
            e.read_images(&[tex], Access::SampledRead);
        });
        let Some(bytes) = bytes else {
            out.status = status::FAILED;
            return;
        };
        if !self.live {
            self.live = true;
            global_always(&alloc::format!(
                "AlloyRenderer: the Vulkan environment probe is LIVE -- {size}px x 6 faces, {mips} mips, GGX \
                 prefiltered and SH9 projected; the faces are lit as the Vulkan forward pass lights (no froxel list)"
            ));
        }
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
        out.binds = 2 * mips;
    }

    /// `slot`'s set 0 at chain level `mip`: the projection's block (every other uniform block the zero buffer),
    /// the capture sampled whole, the SH9 block as storage, and level `mip` stored -- of the capture for the box
    /// chain (the level below as its source), of the published cube otherwise.
    fn bind(&self, e: &mut Encoder, slot: u8, mip: i32, zero: BufferId) {
        let l = &self.layouts[slot as usize];
        let mut uniforms = [BufferBinding::default(); 5];
        let mut nu = 0;
        if l.loose_slot >= 0 {
            uniforms[0] = if slot == SLOT_SH {
                BufferBinding { slot: l.loose_slot as u32, buffer: self.block, offset: 0, bytes: l.block_bytes as i64 }
            } else {
                BufferBinding { slot: l.loose_slot as u32, buffer: zero, offset: 0, bytes: 0 }
            };
            nu = 1;
        }
        for &s in &l.zero_slots[..l.zero_n as usize] {
            uniforms[nu] = BufferBinding { slot: s, buffer: zero, offset: 0, bytes: 0 };
            nu += 1;
        }
        let mut storage = [BufferBinding::default(); 2];
        for (b, &s) in storage.iter_mut().zip(&l.buffer_slots[..l.buffer_n as usize]) {
            *b = BufferBinding { slot: s, buffer: self.sh, offset: 0, bytes: SH_BYTES as i64 };
        }
        let mut sampled = [ImageBinding::default(); 2];
        for (b, &s) in sampled.iter_mut().zip(&l.sampled_slots[..l.sampled_n as usize]) {
            *b = ImageBinding { slot: s, image: self.cap, sampler: self.smp, mip: 0 };
        }
        let mut images = [ImageBinding::default(); 2];
        for (b, &s) in images.iter_mut().zip(&l.storage_slots[..l.storage_n as usize]) {
            *b = if slot == SLOT_BOX {
                ImageBinding { slot: s, image: self.cap, mip: box_level(s, mip), ..ImageBinding::default() }
            } else {
                ImageBinding { slot: s, image: self.tex, mip, ..ImageBinding::default() }
            };
        }
        e.bind_set(
            0,
            &Bindings {
                uniforms: &uniforms[..nu],
                storage: &storage[..l.buffer_n as usize],
                sampled: &sampled[..l.sampled_n as usize],
                storage_images: &images[..l.storage_n as usize],
            },
        );
    }

    /// The cubes' move-back follow on `dev`: [`FOLLOW_REVOKE`] and [`FOLLOW_CANCEL`] bits, 0 on another device.
    pub fn follow(&mut self, dev: &impl PassDevice) -> u8 {
        if self.key != dev.key() {
            return 0;
        }
        let (tex, cap) = (self.tex, self.cap);
        self.track.follow(dev, tex, cap)
    }

    /// What the capture and the probe's readers see on `dev`.
    pub fn view(&mut self, dev: &impl PassDevice) -> ProbeView {
        self.adopt(dev.key());
        ProbeView {
            cap: self.cap,
            tex: self.tex,
            depth: self.depth,
            sh: self.sh,
            smp: self.smp,
            size: self.size,
            mips: self.mips,
            failed: u8::from(self.failed),
            _pad: [0; 3],
        }
    }
}

/// The lifetime owner: one probe per process, keyed by device.
pub static PROBE: SpinMutex<ProbeState> = SpinMutex::new(ProbeState::fresh(0));

#[cfg(test)]
mod tests;
