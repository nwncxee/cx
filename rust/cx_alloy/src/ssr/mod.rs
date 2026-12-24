//! Screen-space reflections on Vulkan (C# `AlloyRenderer.VkSsr.cs`): the colour pass writes the record pair this pass
//! makes, then after the deferred walk
//!
//! - a dry scan, one frame in eight while reflective pixels are on screen and every frame once none are, counts the
//!   record's reflective texels into a readback ring, so a frame whose last landed scan found none skips the rest;
//! - compute folds the frame depth into a hi-Z pyramid of 1 / view depth and the lit colour into a mip chain (the
//!   planar mirror's draw into one of its own when it drew);
//! - the trace (`cx_ssrtrace_f`) finds a hit per block, the resolve (`cx_ssrres_f`) weighs its own and its
//!   neighbours' hits against the probe and the mirror at full size, and the temporal stage (`cx_ssrhist_f`) blends
//!   that over its history pair and adds it onto the scene colour.
//!
//! This pass owns the targets, the programs (the downsamplers and the dry scan are compute the shim compiles; the
//! three stages are reflected), their samplers and pipelines, the history and the dry ring. The shim keeps the
//! texts, the planar mirror's draw (the world's batches) and the probe. What a frame does is
//! `cx_core::alloy::pass::ssr`'s.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::ssr::{
    DRY_SLOTS, SPD_LEVELS, base_shift,
    cap_moved, clamp_shift, dry_arg, dry_due, dry_group, dry_groups, dry_skip, epoch_next, levels, next_slot,
    planar_levels, planar_side, side_at, spd_count, spd_passes, steps, tile_groups, trace_side, wanted,
};
pub use cx_core::alloy::pass::ssr::{
    SLOT_DRY, SLOT_HIST, SLOT_HIZ, SLOT_HIZ_HALF, SLOT_MIP, SLOT_RESOLVE, SLOT_TRACE, SLOTS, arg_epoch, arg_slot,
};
use cx_core::alloy::tails::core_math::{mat4_invert, mat4_mul};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    Access, BufferBinding, BufferDescFfi, BufferId, BufferUse, ColorAttachment, CopyBufferCmd, Filter, Format,
    ImageBinding, ImageDescFfi, ImageId, ImageKind, ImageUse, LoadOp, MemoryKind, MipMode, PipelineId, Rect,
    SAMPLER_UNSET, SamplerDescFfi, SamplerId, StoreOp, Wrap,
};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::reflect::{Blend, ENGINE_SLOT, IMPULSES_SLOT, Inputs, NO_ROLE, Reflected, Skip, Slot, Source, UniformArena};
use crate::ssao::HistoryTrack;
use crate::{encoded, status};

/// The compute programs' labels, by slot (`SLOT_HIZ` .. `SLOT_DRY`).
const COMPUTE: [&str; 4] = ["vk ssr hi-Z", "vk ssr hi-Z half", "vk ssr colour chain", "vk ssr dry scan"];
/// The first reflected slot: `refl[slot - REFL_FIRST]`.
const REFL_FIRST: u8 = SLOT_TRACE;

/// The dry scan's storage binding (C# `SsboSlots.ReadbackOut`).
const READBACK_OUT: u32 = 8;

/// What was said once.
const SAID_TARGETS: u8 = 1;
const SAID_ARENA: u8 = 2;
const SAID_SKIP: u8 = 4;

/// What arms the pass ahead of the colour pass (C# mirror `RustAlloySsrArm`, 28 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SsrArm {
    /// The frame's render size.
    pub w: i32,
    pub h: i32,
    /// `light.ssrdetail`: log2 of the trace's block.
    pub shift: i32,
    /// `AlloyRenderer.Viz`: a debug view draws instead of the lit frame.
    pub viz: i32,
    /// The device's `maxComputeWorkGroupInvocations`: the dry scan's group side.
    pub max_inv: u32,
    /// The record pair's weight format (C# `VkColourState.SsrRecW`), a [`Format`] byte.
    pub rec_w_fmt: u8,
    /// The colour pass writes the G-buffer this frame.
    pub gbuf: u8,
    /// `light.ssr`.
    pub knob: u8,
    /// A probe capture draws (the history stays the screen's).
    pub capturing: u8,
    pub last_try: u8,
    pub _pad: [u8; 3],
}

/// One frame's terms (C# mirror `RustAlloySsrFrame`, 280 bytes). Matrices are row-major `System.Numerics` order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SsrFrame {
    pub view: [f32; 16],
    pub proj: [f32; 16],
    /// The view-projection the next frame's history reprojects through.
    pub vp: [f32; 16],
    pub near: f32,
    pub far: f32,
    /// `light.ssrrough`: the roughness cap.
    pub cap: f32,
    /// The probe's mips as the resolve's block carries them (0: no probe).
    pub probe_mips: f32,
    /// The frame depth and the lit colour the reflections land in.
    pub depth: ImageId,
    pub hdr: ImageId,
    /// The colour state's bilinear, clamped sampler: the colour chain's base and the history.
    pub linear: SamplerId,
    /// What a sampler with nothing to read binds: `[2D, 3D]`.
    pub stand_in: [ImageId; 2],
    /// The cube `uProbe` reads (the live probe, else the stand-in cube) and its sampler.
    pub probe: ImageId,
    pub probe_smp: SamplerId,
    /// What a uniform block the pass does not fill binds.
    pub zero_ubo: BufferId,
    /// The probe's harmonics block at its slot (a null buffer: not live).
    pub probe_sh: BufferBinding,
    /// `AlloyRenderer.FrameSeq`: the noise phase and the dry scan's cadence.
    pub frame: i32,
    /// The frame's number: the uniform arena starts over on a new one.
    pub seq: u32,
    /// The mirror plane's world z (with `pl_on`).
    pub pl_z: f32,
    /// The planar mirror drew this frame (its targets from [`SsrState::planar`]).
    pub pl_on: u8,
    pub last_try: u8,
    pub _pad: [u8; 2],
}

/// What a call answers (C# mirror `RustAlloySsrOut`, 52 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SsrOut {
    /// A [`crate::status`] code.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: the slots to load, a bit each.
    pub need: u8,
    pub _pad: [u8; 2],
    /// The bytes pending for `cxrs_alloy_take` (0: none).
    pub bytes: i32,
    /// [`SsrState::begin`]: the callback word of the dry scan it recorded (-1: none), and the ring it lands in.
    pub dry_arg: i32,
    pub dry_read: BufferId,
    /// Descriptor sets bound, for the shim's bind tally.
    pub post_binds: i32,
    pub compute_binds: i32,
    /// The dry scan's group side the shim compiles its text at.
    pub dry_group: i32,
    /// [`SsrState::arm`]: the record pair the colour pass attaches.
    pub rec_n: ImageId,
    pub rec_w: ImageId,
    /// [`SsrState::planar`]: the mirror's draw target and depth at its size.
    pub pl_col: ImageId,
    pub pl_depth: ImageId,
    pub pl_w: i32,
    pub pl_h: i32,
}

/// The samplers each stage reads, by role: [`SsrState::record`] fills them in this order.
fn role_of(name: &str) -> u8 {
    match name {
        "uDepth" => 0,
        "uColor" => 1,
        "uHiZ" => 2,
        "uRecN" => 3,
        "uRecW" => 4,
        "uTrace" => 5,
        "uRes" => 6,
        "uHist" => 7,
        "uProbe" => 8,
        "uPlanar" => 9,
        _ => NO_ROLE,
    }
}
const ROLES: usize = 10;

/// The pass's programs, targets, history and dry ring on one device.
pub struct SsrState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    progs: [Program; 4],
    refl: [Slot; 3],
    point: SamplerId,
    trilinear: SamplerId,
    /// Stood down until a shader reload (said): surfaces keep their own lighting.
    failed: bool,
    arena: UniformArena,
    /// The record pair, the hi-Z pyramid, the colour copy's chain, the trace, the resolve and the history pair.
    rec_n: ImageId,
    rec_w: ImageId,
    pyr: ImageId,
    col: ImageId,
    out: ImageId,
    resolved: ImageId,
    hist: [ImageId; 2],
    /// The size, detail and record format the targets were made at.
    w: i32,
    h: i32,
    shift: i32,
    rec_fmt: u8,
    levels: i32,
    col_levels: i32,
    col_shift: i32,
    ow: i32,
    oh: i32,
    /// The history pair: `hist_at` names the one last frame wrote, `track.valid` that it holds that frame's, seen
    /// through `prev_vp`.
    hist_at: usize,
    track: HistoryTrack,
    prev_vp: [f32; 16],
    /// The planar mirror's draw target, depth and chain.
    pl_col: ImageId,
    pl_depth: ImageId,
    pl_mip: ImageId,
    pl_w: i32,
    pl_h: i32,
    pl_levels: i32,
    pl_failed: bool,
    pl_live: bool,
    /// The dry ring: a device word the scan ORs into, copied into the readback slot `cursor` names.
    dry_dev: BufferId,
    dry_read: BufferId,
    /// The ring's buffers were refused: no scan, so no frame skips.
    dry_off: bool,
    dry_group: i32,
    epoch: i32,
    cursor: i32,
    pending: [bool; DRY_SLOTS as usize],
    count: u32,
    dry_valid: bool,
    /// The cap the scans in flight counted under (-1: none yet).
    dry_cap: f32,
    /// [`Self::arm`] armed this frame; [`Self::begin`] ran and left these inverses for [`Self::record`].
    armed: bool,
    begun: bool,
    inv_proj: [f32; 16],
    inv_view: [f32; 16],
    said: u8,
    live: bool,
}

impl SsrState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [Program::Wanted; 4],
            refl: [Slot::Wanted, Slot::Wanted, Slot::Wanted],
            point: SamplerId(0),
            trilinear: SamplerId(0),
            failed: false,
            arena: UniformArena::new(),
            rec_n: ImageId(0),
            rec_w: ImageId(0),
            pyr: ImageId(0),
            col: ImageId(0),
            out: ImageId(0),
            resolved: ImageId(0),
            hist: [ImageId(0); 2],
            w: 0,
            h: 0,
            shift: 0,
            rec_fmt: 0,
            levels: 0,
            col_levels: 0,
            col_shift: 0,
            ow: 0,
            oh: 0,
            hist_at: 0,
            track: HistoryTrack { seen: 0, valid: false },
            prev_vp: [0.0; 16],
            pl_col: ImageId(0),
            pl_depth: ImageId(0),
            pl_mip: ImageId(0),
            pl_w: 0,
            pl_h: 0,
            pl_levels: 0,
            pl_failed: false,
            pl_live: false,
            dry_dev: BufferId(0),
            dry_read: BufferId(0),
            dry_off: false,
            dry_group: 8,
            epoch: 0,
            cursor: 0,
            pending: [false; DRY_SLOTS as usize],
            count: 0,
            dry_valid: false,
            dry_cap: -1.0,
            armed: false,
            begun: false,
            inv_proj: [0.0; 16],
            inv_view: [0.0; 16],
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

    fn say(&mut self, bit: u8, line: &str) {
        if self.said & bit == 0 {
            self.said |= bit;
            global_always(line);
        }
    }

    /// Loads one compute slot (`SLOT_HIZ` .. `SLOT_DRY`) from the shim's SPIR-V: 0 or the refusal code.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        let Some(label) = COMPUTE.get(slot as usize) else { return status::BAD_SLOT };
        let p = &mut self.progs[slot as usize];
        let code = crate::device::load_program(dev, p, ProgramKind::Compute, a, b, label);
        if code != 0 && !last {
            *p = Program::Wanted;
        }
        if code != 0 && last && slot == SLOT_DRY {
            global_always("AlloyRenderer: the Vulkan reflections' dry scan did not build -- every frame traces");
        }
        code
    }

    /// Loads one stage (`SLOT_TRACE`, `SLOT_RESOLVE`, `SLOT_HIST`) from the shim's reflected text.
    pub fn load_reflected(&mut self, dev: &impl PassDevice, slot: u8, src: &Source<'_>, last: bool) -> u8 {
        self.adopt(dev.key());
        let Some(i) = slot.checked_sub(REFL_FIRST).map(usize::from).filter(|&i| i < self.refl.len()) else {
            return status::BAD_SLOT;
        };
        self.refl[i].load(dev, src, role_of, last)
    }

    /// The programs and their pipelines go; the dry scan's, built from the shim's own text, stays (as the C# kept it).
    fn drop_stages(&mut self, dev: &impl PassDevice) {
        for p in &mut self.progs[..SLOT_DRY as usize] {
            p.drop_on(dev);
        }
        for r in &mut self.refl {
            r.drop_on(dev);
        }
    }

    /// A shader reload: every stage is wanted again and a stand-down lifts. Targets, samplers and history stay.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.drop_stages(dev);
        self.failed = false;
    }

    /// The wanted slots' bits (the dry scan's only until its buffers were refused).
    fn wanted(&self) -> u8 {
        let mut need = 0;
        for (i, p) in self.progs.iter().enumerate() {
            if *p == Program::Wanted && !(i == SLOT_DRY as usize && self.dry_off) {
                need |= 1 << i;
            }
        }
        for (i, r) in self.refl.iter().enumerate() {
            if r.is_wanted() {
                need |= 1 << (i + REFL_FIRST as usize);
            }
        }
        need
    }

    fn answer(&self, out: &mut SsrOut, status: u8) {
        *out = SsrOut { status, dry_arg: -1, dry_group: self.dry_group, dry_read: self.dry_read, ..SsrOut::default() };
    }

    /// The samplers, the three stages' pipelines and the dry ring, made once per device. `Err` with the status:
    /// `IDLE` while the device builds a refused pipeline again, which the next frame asks for.
    fn ensure(&mut self, dev: &impl PassDevice, last_try: bool) -> Result<(), u8> {
        let core = self.progs[..SLOT_DRY as usize].iter().all(|p| p.id().is_some());
        let mut ok = core && self.refl.iter_mut().all(|r| r.get().is_some());
        for (smp, mip, filter) in [(&mut self.point, MipMode::Nearest, Filter::Nearest), (&mut self.trilinear, MipMode::Linear, Filter::Linear)] {
            if ok && smp.is_null() {
                match dev.sampler(&sampler(filter, mip)) {
                    Ok(s) => *smp = s,
                    Err(_) => ok = false,
                }
            }
        }
        if ok {
            let [tr, rs, hs] = &mut self.refl;
            let (Some(tr), Some(rs), Some(hs)) = (tr.get(), rs.get(), hs.get()) else { return Err(status::FAILED) };
            let made = tr
                .pipe(dev, Format::Rgba32F as u8, Blend::None)
                .and_then(|_| rs.pipe(dev, Format::Rgba16F as u8, Blend::None))
                .and_then(|_| hs.pipe_beside(dev, Format::Rgba16F as u8, Blend::None, Some((Format::Rgba16F as u8, Blend::Add))));
            if made == Err(Skip::NotYet) {
                return Err(status::IDLE);
            }
            ok = made.is_ok();
        }
        if !ok {
            self.drop_stages(dev);
            self.failed = true;
            global_always(
                "AlloyRenderer: a Vulkan screen-space reflection program or pipeline was REFUSED (logged above) -- \
                 surfaces keep their own lighting alone on Vulkan this session",
            );
            return Err(status::FAILED);
        }
        if self.progs[SLOT_DRY as usize].id().is_some() && !self.dry_off {
            let ring = [
                (&mut self.dry_dev, 4, (BufferUse::STORAGE | BufferUse::COPY_SRC | BufferUse::COPY_DST).bits(), MemoryKind::Device, "vk ssr dry count"),
                (&mut self.dry_read, 4 * DRY_SLOTS as i64, BufferUse::COPY_DST.bits(), MemoryKind::Readback, "vk ssr dry readback"),
            ];
            for (buf, bytes, usage, memory, label) in ring {
                if !buf.is_null() {
                    continue;
                }
                let d = BufferDescFfi { bytes, usage, memory: memory as u8, ..BufferDescFfi::default() };
                match dev.buffer(&d, label, last_try).map_err(|r| Made::of(r, last_try)) {
                    Ok(b) => *buf = b,
                    Err(Made::Room) => return Err(status::NEED_ROOM),
                    Err(Made::Refused) => {
                        self.dry_off = true;
                        global_always("AlloyRenderer: the Vulkan reflections' dry ring was REFUSED (logged above) -- every frame traces");
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn drop_targets(&mut self, dev: &impl PassDevice) {
        for id in [self.rec_n, self.rec_w, self.pyr, self.col, self.out, self.resolved, self.hist[0], self.hist[1]] {
            dev.drop_image(id);
        }
        (self.rec_n, self.rec_w, self.pyr, self.col) = (ImageId::NULL, ImageId::NULL, ImageId::NULL, ImageId::NULL);
        (self.out, self.resolved, self.hist) = (ImageId::NULL, ImageId::NULL, [ImageId::NULL; 2]);
        (self.w, self.h) = (0, 0);
    }

    /// The records, pyramid, resolve and history pair at the frame's size, the colour copy from level
    /// [`base_shift`] of it with its full chain, and the trace a texel per block; remade, and the history and the
    /// dry ring's answers dropped, on a resize, a detail change or a new record format.
    fn targets(&mut self, dev: &impl PassDevice, w: i32, h: i32, shift: i32, rec_fmt: u8, last_try: bool) -> Result<(), Made> {
        if !self.out.is_null() && (w, h, shift, rec_fmt) == (self.w, self.h, self.shift, self.rec_fmt) {
            return Ok(());
        }
        self.drop_targets(dev);
        let hi = base_shift(shift);
        let (hw, hh) = (side_at(w, hi), side_at(h, hi));
        self.levels = levels(hw, hh);
        self.col_levels = levels(hw, hh);
        self.col_shift = hi;
        (self.ow, self.oh) = (trace_side(w, shift), trace_side(h, shift));
        self.track.valid = false;
        self.dry_valid = false;
        self.epoch = epoch_next(self.epoch);
        let attach = (ImageUse::SAMPLED | ImageUse::COLOR_TARGET).bits();
        let store = (ImageUse::SAMPLED | ImageUse::STORAGE).bits();
        let rgba16 = Format::Rgba16F as u8;
        let (levels, col_levels, ow, oh) = (self.levels, self.col_levels, self.ow, self.oh);
        let made = (|| {
            keep(&mut self.rec_n, image(dev, rgba16, attach, w, h, 1, "vk ssr record n", "lane record", last_try))?;
            keep(&mut self.rec_w, image(dev, rec_fmt, attach, w, h, 1, "vk ssr record w", "lane weight", last_try))?;
            keep(&mut self.pyr, image(dev, Format::R32F as u8, store, hw, hh, levels, "vk ssr hi-Z", "lane second", last_try))?;
            keep(&mut self.col, image(dev, rgba16, store, hw, hh, col_levels, "vk ssr colour", crate::LANE_SMALL, last_try))?;
            keep(&mut self.out, image(dev, Format::Rgba32F as u8, attach, ow, oh, 1, "vk ssr trace", "lane narrow", last_try))?;
            keep(&mut self.resolved, image(dev, rgba16, attach, w, h, 1, "vk ssr resolve", "lane wide", last_try))?;
            // read a frame later: no alias lane
            keep(&mut self.hist[0], image(dev, rgba16, attach, w, h, 1, "vk ssr history 0", "", last_try))?;
            keep(&mut self.hist[1], image(dev, rgba16, attach, w, h, 1, "vk ssr history 1", "", last_try))?;
            Ok(())
        })();
        if let Err(r) = made {
            // a half set is never kept: the next frame tries the whole set again
            self.drop_targets(dev);
            return Err(Made::of(r, last_try));
        }
        (self.w, self.h, self.shift, self.rec_fmt) = (w, h, shift, rec_fmt);
        self.said &= !SAID_TARGETS;
        Ok(())
    }

    /// Ahead of the colour pass: is the record pair attached this frame? `READY` with it; `IDLE` when the
    /// reflections are off, a debug view or a capture draws, or the frame has no size; `NEED_PROGRAMS` for the
    /// texts; `NEED_ROOM`; `FAILED` when stood down, or when this frame's targets were refused.
    pub fn arm(&mut self, dev: &impl PassDevice, f: &SsrArm, out: &mut SsrOut) {
        self.adopt(dev.key());
        self.armed = false;
        self.begun = false;
        self.dry_group = dry_group(f.max_inv);
        // a capture draws into a cube between this frame's and the next: the history stays the screen's
        if f.capturing != 0 {
            return self.answer(out, status::IDLE);
        }
        let want = wanted(f.gbuf != 0, f.viz, f.knob != 0);
        // a frame without the pass leaves the history a frame behind
        self.track.valid &= want;
        if !want {
            self.dry_valid = false;
            self.epoch = epoch_next(self.epoch);
            return self.answer(out, status::IDLE);
        }
        if self.failed {
            return self.answer(out, status::FAILED);
        }
        let need = self.wanted();
        if need != 0 {
            self.answer(out, status::NEED_PROGRAMS);
            out.need = need;
            return;
        }
        let last_try = f.last_try != 0;
        if let Err(s) = self.ensure(dev, last_try) {
            // so does one whose pipeline waits
            self.track.valid &= s != status::IDLE;
            return self.answer(out, s);
        }
        if f.w <= 0 || f.h <= 0 {
            return self.answer(out, status::IDLE);
        }
        match self.targets(dev, f.w, f.h, clamp_shift(f.shift), f.rec_w_fmt, last_try) {
            Ok(()) => {}
            Err(Made::Room) => return self.answer(out, status::NEED_ROOM),
            Err(Made::Refused) => {
                self.say(
                    SAID_TARGETS,
                    &format!(
                        "AlloyRenderer: a {}x{} Vulkan screen-space reflection target was REFUSED (logged above) -- no \
                         reflections while it is",
                        f.w, f.h
                    ),
                );
                return self.answer(out, status::FAILED);
            }
        }
        self.track.follow(dev, self.hist[0], self.hist[1]);
        self.armed = true;
        self.answer(out, status::READY);
        (out.rec_n, out.rec_w) = (self.rec_n, self.rec_w);
    }

    /// The planar mirror's targets at 1/`div` of the `vw` x `vh` viewport, remade on a resize (after
    /// [`Self::arm`] this frame, before or after [`Self::begin`]: the chain is never deeper than the colour copy's). `READY` with them; `NEED_ROOM`;
    /// `FAILED` once refused, and the mirror sits the session out.
    pub fn planar(&mut self, dev: &impl PassDevice, vw: i32, vh: i32, div: i32, last_try: bool, out: &mut SsrOut) {
        self.adopt(dev.key());
        if self.pl_failed || !(self.armed || self.begun) {
            return self.answer(out, status::FAILED);
        }
        let (w, h) = (planar_side(vw, div), planar_side(vh, div));
        if self.pl_mip.is_null() || (self.pl_w, self.pl_h) != (w, h) {
            for id in [self.pl_col, self.pl_depth, self.pl_mip] {
                dev.drop_image(id);
            }
            (self.pl_col, self.pl_depth, self.pl_mip) = (ImageId::NULL, ImageId::NULL, ImageId::NULL);
            self.pl_levels = planar_levels(w, h, self.col_levels);
            let pl_levels = self.pl_levels;
            let made = (|| {
                let colour = (ImageUse::SAMPLED | ImageUse::COLOR_TARGET).bits();
                let depth = (ImageUse::DEPTH_TARGET | ImageUse::TRANSIENT).bits();
                let chain = (ImageUse::SAMPLED | ImageUse::STORAGE).bits();
                keep(&mut self.pl_col, image(dev, Format::Rgba16F as u8, colour, w, h, 1, "vk ssr mirror", "", last_try))?;
                keep(&mut self.pl_depth, image(dev, Format::D32F as u8, depth, w, h, 1, "vk ssr mirror depth", "", last_try))?;
                keep(&mut self.pl_mip, image(dev, Format::Rgba16F as u8, chain, w, h, pl_levels, "vk ssr mirror chain", "", last_try))?;
                Ok(())
            })();
            if let Err(r) = made {
                for id in [self.pl_col, self.pl_depth, self.pl_mip] {
                    dev.drop_image(id);
                }
                (self.pl_col, self.pl_depth, self.pl_mip) = (ImageId::NULL, ImageId::NULL, ImageId::NULL);
                if Made::of(r, last_try) == Made::Room {
                    return self.answer(out, status::NEED_ROOM);
                }
                self.pl_failed = true;
                global_always(&format!(
                    "AlloyRenderer: the {w}x{h} Vulkan planar mirror target was REFUSED (logged above) -- mirror \
                     reflections are off on Vulkan this session"
                ));
                return self.answer(out, status::FAILED);
            }
            (self.pl_w, self.pl_h) = (w, h);
        }
        self.answer(out, status::READY);
        (out.pl_col, out.pl_depth, out.pl_w, out.pl_h) = (self.pl_col, self.pl_depth, w, h);
    }

    /// After the deferred walk, ahead of the planar mirror: the cameras' inverses, and the dry scan when one is due.
    /// `READY` (splice `bytes` when there are any, and hand `dry_arg` to the frame's completion when it is not -1);
    /// `IDLE` when [`Self::arm`] did not arm this frame or a camera does not invert.
    pub fn begin(&mut self, dev: &impl PassDevice, f: &SsrFrame, out: &mut SsrOut) {
        self.adopt(dev.key());
        self.begun = false;
        if !self.armed {
            return self.answer(out, status::IDLE);
        }
        self.armed = false;
        let (Some(inv_proj), Some(inv_view)) = (mat4_invert(&f.proj), mat4_invert(&f.view)) else {
            return self.answer(out, status::IDLE);
        };
        (self.inv_proj, self.inv_view) = (inv_proj, inv_view);
        if cap_moved(self.dry_cap, f.cap) {
            self.dry_cap = f.cap;
            self.dry_valid = false;
            self.epoch = epoch_next(self.epoch);
        }
        self.answer(out, status::READY);
        self.begun = true;
        // while reflective pixels are present, a frame in eight checks the view has not gone dry; once dry, every
        // frame does, so newly wetted ground lights up at once
        let Some(pipe) = self.progs[SLOT_DRY as usize].id() else { return };
        let slot = self.cursor;
        let ring = !self.dry_dev.is_null() && !self.dry_read.is_null() && !self.pending[slot as usize];
        if !ring || !dry_due(self.dry_valid, self.count, f.frame) {
            return;
        }
        let (g, dry_dev, dry_read) = (self.dry_group, self.dry_dev, self.dry_read);
        let (rec_n, rec_w, point, w, h) = (self.rec_n, self.rec_w, self.point, self.w, self.h);
        let recorded = encoded::record(|e| {
            e.zero_buffer(dry_dev, 0, 4);
            e.read_images(&[rec_n, rec_w], Access::SampledRead);
            e.set_pipeline(pipe);
            let storage = [BufferBinding { slot: READBACK_OUT, buffer: dry_dev, offset: 0, bytes: 0 }];
            let sampled = [
                ImageBinding { slot: 0, image: rec_n, sampler: point, mip: 0 },
                ImageBinding { slot: 1, image: rec_w, sampler: point, mip: 0 },
            ];
            e.bind_set(0, &Bindings { storage: &storage, sampled: &sampled, ..Bindings::default() });
            e.push_constants(0, &f.cap.to_le_bytes());
            e.dispatch(dry_groups(w, g), dry_groups(h, g), 1);
            e.copy_buffer(CopyBufferCmd {
                src: dry_dev,
                src_offset: 0,
                dst: dry_read,
                dst_offset: i64::from(slot) * 4,
                bytes: 4,
                ..CopyBufferCmd::default()
            });
        });
        let Some(bytes) = recorded else { return };
        self.cursor = next_slot(slot);
        self.pending[slot as usize] = true;
        (out.bytes, out.dry_arg, out.compute_binds) = (bytes as i32, dry_arg(self.epoch, slot), 1);
    }

    /// A dry scan's completion: `hit` is the word read back from its slot of the ring when the frame `ran` and the
    /// read succeeded (`read`). A scan of an older epoch (the cap, the size or the view moved since) only frees its slot.
    pub fn landed(&mut self, arg: i32, read: bool, hit: u32) {
        self.pending[arg_slot(arg) as usize] = false;
        if arg_epoch(arg) == self.epoch && read {
            self.count = hit;
            self.dry_valid = true;
        }
    }

    /// After the planar mirror (`f.pl_on` = it drew): the pyramid, the colour chains, the trace, the resolve, and
    /// the temporal pass into its history and the scene colour. `RECORDED`; `IDLE` when the frame was not begun or
    /// the last scan found the view dry; `NEED_ROOM` for the block arena; `FAILED` when it was refused or full.
    pub fn record(&mut self, dev: &impl PassDevice, f: &SsrFrame, out: &mut SsrOut) {
        self.adopt(dev.key());
        if !self.begun {
            return self.answer(out, status::IDLE);
        }
        let pl_on = f.pl_on != 0 && !self.pl_mip.is_null();
        if dry_skip(self.dry_valid, self.count, pl_on) {
            self.begun = false;
            self.track.valid = false;
            return self.answer(out, status::IDLE);
        }
        match self.arena.ensure(dev, "vk ssr blocks", f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => return self.answer(out, status::NEED_ROOM),
            Err(Made::Refused) => {
                self.begun = false;
                self.say(SAID_ARENA, "AlloyRenderer: the Vulkan reflections' uniform block was REFUSED (logged above) -- they do not run");
                return self.answer(out, status::FAILED);
            }
        }
        self.begun = false;
        self.arena.begin(f.seq);
        let hi = base_shift(self.shift);
        let r = Run {
            hiz: self.progs[if hi > 0 { SLOT_HIZ_HALF } else { SLOT_HIZ } as usize].id().unwrap_or(PipelineId::NULL),
            mip: self.progs[SLOT_MIP as usize].id().unwrap_or(PipelineId::NULL),
            point: self.point,
            trilinear: self.trilinear,
            pyr: self.pyr,
            col: self.col,
            rec_n: self.rec_n,
            rec_w: self.rec_w,
            out: self.out,
            resolved: self.resolved,
            prev: self.hist[self.hist_at],
            next: self.hist[self.hist_at ^ 1],
            pl_mip: if pl_on { self.pl_mip } else { ImageId::NULL },
            pl_col: self.pl_col,
            w: self.w,
            h: self.h,
            ow: self.ow,
            oh: self.oh,
            levels: self.levels,
            col_levels: self.col_levels,
            hi,
            shift: self.shift,
            col_shift: self.col_shift,
            pl_w: self.pl_w,
            pl_h: self.pl_h,
            pl_levels: self.pl_levels,
            inv_proj: self.inv_proj,
            inv_view: self.inv_view,
            // this frame's view space straight into last frame's clip space: row-vector order, the inverse first
            prev_vp_view: mat4_mul(&self.inv_view, &self.prev_vp),
            hist_on: i32::from(self.track.valid),
        };
        let arena = &mut self.arena;
        let [tr, rs, hs] = &mut self.refl;
        let (Some(tr), Some(rs), Some(hs)) = (tr.get(), rs.get(), hs.get()) else {
            return self.answer(out, status::FAILED);
        };
        let mut ran = Err(Skipped::Block);
        let recorded = encoded::record(|e| ran = encode(dev, e, arena, [tr, rs, hs], &r, f));
        let (bytes, (post, compute)) = match (recorded, ran) {
            (Some(bytes), Ok(n)) => (bytes, n),
            (_, Err(Skipped::Draw)) => {
                self.say(SAID_SKIP, "AlloyRenderer: the Vulkan reflections NOT DRAWN -- a stage's pipeline was refused or it reads a block the pass does not bind");
                return self.answer(out, status::FAILED);
            }
            _ => return self.answer(out, status::FAILED),
        };
        self.hist_at ^= 1;
        self.track.valid = true;
        self.prev_vp = f.vp;
        self.answer(out, status::RECORDED);
        (out.bytes, out.post_binds, out.compute_binds) = (bytes as i32, post, compute);
        if !self.live {
            self.live = true;
            let (w, h, l, cl, s) = (self.w, self.h, self.levels, self.col_levels, self.shift);
            global_always(&format!(
                "AlloyRenderer: the Vulkan screen-space reflections are LIVE -- {w}x{h} records, a {l}-level hi-Z in {} \
                 dispatch(es), the colour copy at 1/{} with {cl} mips in {}, a ray per {}x{} block ({}x{}), resolved and \
                 kept over frames at {w}x{h}",
                spd_passes(l),
                1 << self.col_shift,
                spd_passes(cl),
                1 << s,
                1 << s,
                self.ow,
                self.oh
            ));
        }
        if pl_on && !self.pl_live {
            self.pl_live = true;
            global_always(&format!(
                "AlloyRenderer: the Vulkan planar mirror is LIVE -- the opaque set mirrored across the ground at the \
                 player's feet into {}x{}, {} mips",
                self.pl_w, self.pl_h, self.pl_levels
            ));
        }
    }

    /// The world edge and a camera cut: the history shows another place, and the dry ring's answers another view.
    pub fn revoke(&mut self) {
        self.track.valid = false;
        self.dry_valid = false;
        self.epoch = epoch_next(self.epoch);
    }
}

/// What one record reads of the state, copied out so the three programs can be borrowed beside the arena.
#[derive(Clone, Copy)]
struct Run {
    hiz: PipelineId,
    mip: PipelineId,
    point: SamplerId,
    trilinear: SamplerId,
    pyr: ImageId,
    col: ImageId,
    rec_n: ImageId,
    rec_w: ImageId,
    out: ImageId,
    resolved: ImageId,
    prev: ImageId,
    next: ImageId,
    /// Null when the mirror did not draw this frame.
    pl_mip: ImageId,
    pl_col: ImageId,
    w: i32,
    h: i32,
    ow: i32,
    oh: i32,
    levels: i32,
    col_levels: i32,
    hi: i32,
    shift: i32,
    col_shift: i32,
    pl_w: i32,
    pl_h: i32,
    pl_levels: i32,
    inv_proj: [f32; 16],
    inv_view: [f32; 16],
    prev_vp_view: [f32; 16],
    hist_on: i32,
}

/// Why a record drew nothing: the arena was full, or a stage could not draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Skipped {
    Block,
    Draw,
}

/// The record's commands; answers the post and compute sets bound.
fn encode(
    dev: &impl PassDevice,
    e: &mut Encoder,
    arena: &mut UniformArena,
    [tr, rs, hs]: [&mut Reflected; 3],
    r: &Run,
    f: &SsrFrame,
) -> Result<(i32, i32), Skipped> {
    let nf = [f.near, f.far];
    let tl = [tr.loc("uProj"), tr.loc("uInvProj"), tr.loc("uView"), tr.loc("uNf"), tr.loc("uSsr"), tr.loc("uFrame")];
    let tb = tr.fill(e, arena, |b| {
        b.mat4(tl[0], &f.proj);
        b.mat4(tl[1], &r.inv_proj);
        b.mat4(tl[2], &f.view);
        b.vec2(tl[3], nf);
        b.vec4(tl[4], [f.cap, steps(r.shift), r.shift as f32, r.shift as f32]);
        b.i32(tl[5], f.frame);
    });
    let rl = [
        rs.loc("uInvProj"),
        rs.loc("uView"),
        rs.loc("uInvView"),
        rs.loc("uNf"),
        rs.loc("uCap"),
        rs.loc("uProbeMips"),
        rs.loc("uShift"),
        rs.loc("uColShift"),
        rs.loc("uPlane"),
        rs.loc("uFrame"),
    ];
    let on = !r.pl_mip.is_null();
    let rb = rs.fill(e, arena, |b| {
        b.mat4(rl[0], &r.inv_proj);
        b.mat4(rl[1], &f.view);
        b.mat4(rl[2], &r.inv_view);
        b.vec2(rl[3], nf);
        b.f32(rl[4], f.cap);
        b.f32(rl[5], f.probe_mips);
        b.i32(rl[6], r.shift);
        b.i32(rl[7], r.col_shift);
        b.vec4(rl[8], if on { [f.pl_z, 1.0, 0.0, 0.0] } else { [0.0; 4] });
        b.i32(rl[9], f.frame);
    });
    let hl = [hs.loc("uInvProj"), hs.loc("uPrevVpView"), hs.loc("uHistOn")];
    let hb = hs.fill(e, arena, |b| {
        b.mat4(hl[0], &r.inv_proj);
        b.mat4(hl[1], &r.prev_vp_view);
        b.i32(hl[2], r.hist_on);
    });
    let (Ok(tb), Ok(rb), Ok(hb)) = (tb, rb, hb) else { return Err(Skipped::Block) };

    let mut compute = spd_chain(e, r.hiz, f.depth, r.point, r.pyr, side_at(r.w, r.hi), side_at(r.h, r.hi), r.levels, nf);
    compute += spd_chain(e, r.mip, f.hdr, f.linear, r.col, side_at(r.w, r.col_shift), side_at(r.h, r.col_shift), r.col_levels, nf);
    // the mirror's chain off its draw, through the colour copy's downsampler: never more levels than that copy
    if on {
        compute += spd_chain(e, r.mip, r.pl_col, f.linear, r.pl_mip, r.pl_w, r.pl_h, r.pl_levels, nf);
    }
    e.read_images(&[r.pyr, r.col, r.rec_n, r.rec_w, f.depth, if on { r.pl_mip } else { r.col }, r.prev], Access::SampledRead);

    let roles: [(ImageId, SamplerId); ROLES] = [
        (f.depth, r.point),
        (r.col, r.trilinear),
        (r.pyr, r.point),
        (r.rec_n, r.point),
        (r.rec_w, r.point),
        (r.out, r.point),
        (r.resolved, r.point),
        (r.prev, f.linear),
        (f.probe, f.probe_smp),
        // a frame without the mirror reads the stand-in
        (r.pl_mip, r.trilinear),
    ];
    let sh = [f.probe_sh];
    let zero = |slot| (!f.zero_ubo.is_null()).then_some(BufferBinding { slot, buffer: f.zero_ubo, offset: 0, bytes: 0 });
    let t = Inputs {
        roles: &roles,
        stand_in: f.stand_in,
        fallback: f.linear,
        engine: zero(ENGINE_SLOT),
        impulses: zero(IMPULSES_SLOT),
        blocks: if f.probe_sh.buffer.is_null() { &[] } else { &sh },
        zero_ubo: f.zero_ubo,
        ..Inputs::default()
    };
    let rgba16 = Format::Rgba16F as u8;
    let pipes = (
        tr.pipe(dev, Format::Rgba32F as u8, Blend::None),
        rs.pipe(dev, rgba16, Blend::None),
        hs.pipe_beside(dev, rgba16, Blend::None, Some((rgba16, Blend::Add))),
    );
    let (Ok(tp), Ok(rp), Ok(hp)) = pipes else { return Err(Skipped::Draw) };
    let at = |image, load: LoadOp| ColorAttachment { image, load: load as u8, store: StoreOp::Store as u8, ..ColorAttachment::default() };
    let mut post = stage(e, tr, tp, tb, &t, &[at(r.out, LoadOp::DontCare)], r.ow, r.oh)?;
    e.read_images(&[r.out], Access::SampledRead);
    post += stage(e, rs, rp, rb, &t, &[at(r.resolved, LoadOp::DontCare)], r.w, r.h)?;
    e.read_images(&[r.resolved], Access::SampledRead);
    // the history replaced (cleared to nothing first), the reflection added onto the scene colour
    post += stage(e, hs, hp, hb, &t, &[at(r.next, LoadOp::Clear), at(f.hdr, LoadOp::Load)], r.w, r.h)?;
    Ok((post, compute))
}

/// One full-screen triangle of `p` into `colors` at `w` x `h`. Answers the sets bound.
#[allow(clippy::too_many_arguments)]
fn stage(
    e: &mut Encoder,
    p: &Reflected,
    pipe: PipelineId,
    block: Option<BufferBinding>,
    t: &Inputs<'_>,
    colors: &[ColorAttachment],
    w: i32,
    h: i32,
) -> Result<i32, Skipped> {
    e.begin_render_pass(colors, None);
    let bound = p.bind(e, pipe, block, t);
    if bound.is_ok() {
        e.set_viewport(Rect { x: 0, y: 0, w, h });
        e.draw(3, 1, 0, 0);
    }
    e.end_render_pass();
    bound.map_err(|_| Skipped::Draw)
}

/// `cx_spd_c`'s push block, member for member (C# `SpdPush`).
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SpdPush {
    nf: [f32; 2],
    levels: i32,
    gen_base: i32,
}

/// `img`'s whole `levels`-level chain from `src` (C# `VkSpdChain`): the first dispatch makes the base level and
/// folds it down, each next one starts at the last level the one before it wrote. `nf` is the frame's near and
/// far, which only the hi-Z reads. Answers the sets bound.
#[allow(clippy::too_many_arguments)]
pub fn spd_chain(
    e: &mut Encoder,
    pipe: PipelineId,
    src: ImageId,
    smp: SamplerId,
    img: ImageId,
    w: i32,
    h: i32,
    levels: i32,
    nf: [f32; 2],
) -> i32 {
    if pipe.is_null() || levels < 1 {
        return 0;
    }
    e.set_pipeline(pipe);
    let sampled = [ImageBinding { slot: 0, image: src, sampler: smp, mip: 0 }];
    let mut store = [ImageBinding::default(); SPD_LEVELS as usize];
    let (mut at, mut binds) = (0, 0);
    loop {
        let n = spd_count(levels, at);
        // a level the pass does not write still needs a bound view: the last one it does write stands in
        for (i, b) in store.iter_mut().enumerate() {
            *b = ImageBinding { slot: i as u32, image: img, sampler: SamplerId::NULL, mip: at + (i as i32).min(n - 1) };
        }
        e.bind_set(0, &Bindings { sampled: &sampled, storage_images: &store, ..Bindings::default() });
        e.push_constants(0, bytemuck::bytes_of(&SpdPush { nf, levels: n, gen_base: i32::from(at == 0) }));
        e.dispatch(tile_groups(side_at(w, at)), tile_groups(side_at(h, at)), 1);
        binds += 1;
        at += n - 1;
        if at >= levels - 1 {
            return binds;
        }
    }
}

fn sampler(filter: Filter, mip: MipMode) -> SamplerDescFfi {
    SamplerDescFfi {
        min: filter as u8,
        mag: filter as u8,
        mip: mip as u8,
        wrap: Wrap::Clamp as u8,
        compare: SAMPLER_UNSET,
        wrap_t: SAMPLER_UNSET,
        aniso: 1.0,
        ..SamplerDescFfi::default()
    }
}

/// Keeps a made id in its field (so a later failure in the same set can destroy it).
fn keep(field: &mut ImageId, made: cx_vk::error::Outcome<ImageId>) -> cx_vk::error::Outcome<ImageId> {
    let id = made?;
    *field = id;
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
fn image(
    dev: &impl PassDevice,
    fmt: u8,
    usage: u16,
    w: i32,
    h: i32,
    mips: i32,
    label: &str,
    alias: &str,
    last_try: bool,
) -> cx_vk::error::Outcome<ImageId> {
    let d = ImageDescFfi { kind: ImageKind::Tex2D as u8, fmt, usage, w, h, d: 1, mips, layers: 1, samples: 1 };
    dev.image(&d, label, alias, last_try)
}

/// The lifetime owner: one reflection pass per process, keyed by device.
pub static SSR: SpinMutex<SsrState> = SpinMutex::new(SsrState::fresh(0));

#[cfg(test)]
mod tests;
