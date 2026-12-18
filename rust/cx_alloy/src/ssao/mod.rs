//! Screen-space ambient occlusion on Vulkan, the first pass written in Rust: horizon visibility from the depth
//! prepass, a depth-aware blur, and an accumulator over a full-resolution history pair, which is what the lit
//! stage samples as `uSsao`. The C# side (`managed/Alloy/Pass/SsaoPassVk.cs`) compiles the three stages and
//! the half-depth copy, hands their SPIR-V to [`load_program`], and splices what [`record`] encodes into its
//! command list between the depth prepass and the colour pass.
//!
//! Decisions that are integers and booleans live in `cx_core::alloy::pass::ssao` (Verus); this file owns the
//! device objects, the block's floats and the recording.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::ssao::{
    accumulates, first_view_of_frame, groups, history_continues, noise_frame, should_run, target_side,
};
use cx_core::alloy::tails::core_math::{mat4_invert, mat4_mul};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::knobs::KnobRef;
use cx_host::runtime::log::{global_always, global_info};
use cx_vk::error::TextOut;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    Access, BufferBinding, BufferDescFfi, BufferId, BufferUse, ColorAttachment, Filter, Format, ImageBinding,
    ImageDescFfi, ImageId, ImageKind, ImageUse, LoadOp, MemoryKind, MipMode, PipelineId, Rect, SAMPLER_UNSET,
    SamplerDescFfi, SamplerId, StoreOp, Wrap,
};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// Program slots, the bit each sets in [`SsaoOut::need`] and the `slot` of `cxrs_alloy_program_load`.
pub const SLOT_VISIBILITY: u8 = 0;
pub const SLOT_BLUR: u8 = 1;
pub const SLOT_ACCUMULATE: u8 = 2;
pub const SLOT_HALF_DEPTH: u8 = 3;
const SLOTS: usize = 4;

/// The `layout(binding)` of each sampler in the stages (C# `SsaoPass.SlotDepth/SlotSrc/SlotHist`).
const TEX_DEPTH: u32 = 0;
const TEX_SRC: u32 = 1;
const TEX_HIST: u32 = 2;
/// The `CxSsao` block's binding (C# `UboSlots.Ssao`, `cx_ssaolib.glsl`).
const UBO_SLOT: u32 = 3;

/// The history's share of a pixel that reprojected onto a surface at its own distance (C#
/// `SsaoPass.HistoryWeight`).
pub const HISTORY_WEIGHT: f32 = 0.8;

/// The block as std140 lays it out, 180 bytes; the buffer is [`BLOCK_BYTES`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SsaoBlock {
    pub proj: [f32; 16],
    pub reproj: [f32; 16],
    pub rt: [f32; 4],
    pub jitter: [f32; 2],
    pub radius: f32,
    pub power: f32,
    pub max_px: f32,
    pub weight: f32,
    pub dirs: i32,
    pub steps: i32,
    pub frame: i32,
}

/// The uniform buffer's size: the block rounded to std140's 16 bytes.
pub const BLOCK_BYTES: usize = 192;
const _: () = assert!(size_of::<SsaoBlock>() == 180 && BLOCK_BYTES >= size_of::<SsaoBlock>());

/// The block padded to the buffer, as the shim uploads it.
pub fn block_bytes(b: &SsaoBlock) -> [u8; BLOCK_BYTES] {
    let mut out = [0u8; BLOCK_BYTES];
    out[..size_of::<SsaoBlock>()].copy_from_slice(bytemuck::bytes_of(b));
    out
}

const IDENTITY: [f32; 16] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

/// One frame's inputs, from the shim (C# mirror `RustAlloySsaoFrame`). Matrices are row-major
/// `System.Numerics` order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SsaoFrame {
    /// `AlloyRenderer.FrameSeq`.
    pub seq: i32,
    /// The sampled copy of the prepass depth.
    pub depth: ImageId,
    /// The prepass filled `depth` this frame.
    pub depth_filled: u8,
    /// `ao.on` and the game's SSAO option under its console gate.
    pub active: u8,
    /// The shim's last try after evicting: a create may spill to system RAM instead of refusing for room.
    pub last_try: u8,
    pub _pad: u8,
    /// The engine's `ssao_intensity` as a multiplier (C# `SsaoPass.Strength`).
    pub strength: f32,
    pub jitter: [f32; 2],
    /// The view's viewport, in the frame's pixels.
    pub vx: i32,
    pub vy: i32,
    pub vw: i32,
    pub vh: i32,
    pub proj: [f32; 16],
    /// This frame's jittered view-projection, which the history reprojects from.
    pub vp: [f32; 16],
    /// ...and its unjittered one, which the next frame reprojects into.
    pub vp_clean: [f32; 16],
}

/// What [`record`] answers (C# mirror `RustAlloySsaoOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SsaoOut {
    /// A [`crate::status`] code.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: a bit per slot (`1 << SLOT_*`) the shim should load.
    pub need: u8,
    pub _pad: [u8; 2],
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
    /// Descriptor sets bound, for the shim's per-frame bind tally.
    pub binds: i32,
}

/// What the lit stage reads this frame (C# mirror `RustAlloySsaoView`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SsaoView {
    /// The estimate was recorded this frame: a bind may read `visibility`.
    pub live: u8,
    /// ...at half the frame's extent, unaccumulated: the lit stage upsamples it (`uSsaoHalf`).
    pub half: u8,
    pub _pad: [u8; 2],
    pub visibility: ImageId,
}

/// The knobs a record reads, taken once per record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knobs {
    pub radius: f32,
    pub strength: f32,
    pub dirs: i32,
    pub steps: i32,
    pub max_px: f32,
    pub blur: bool,
    /// `post.halfres`.
    pub half: bool,
}

static K_RADIUS: KnobRef = KnobRef::new(b"ao.radius");
static K_STRENGTH: KnobRef = KnobRef::new(b"ao.strength");
static K_DIRS: KnobRef = KnobRef::new(b"ao.dirs");
static K_STEPS: KnobRef = KnobRef::new(b"ao.steps");
static K_MAXPX: KnobRef = KnobRef::new(b"ao.maxpx");
static K_BLUR: KnobRef = KnobRef::new(b"ao.blur");
static K_HALF: KnobRef = KnobRef::new(b"post.halfres");

impl Knobs {
    /// The shipped defaults (C# `Ao` and `Post.HalfRes`): what an unbound knob reads as.
    pub const DEFAULT: Knobs =
        Knobs { radius: 0.6, strength: 2.2, dirs: 1, steps: 3, max_px: 130.0, blur: true, half: true };

    /// The live values: lock-free atomic reads, no call into C#.
    pub fn live() -> Self {
        let d = Self::DEFAULT;
        Knobs {
            radius: K_RADIUS.f32_or(d.radius),
            strength: K_STRENGTH.f32_or(d.strength),
            dirs: K_DIRS.i32_or(d.dirs),
            steps: K_STEPS.i32_or(d.steps),
            max_px: K_MAXPX.f32_or(d.max_px),
            blur: K_BLUR.bool_or(d.blur),
            half: K_HALF.bool_or(d.half),
        }
    }
}

/// The history pair's validity and the residency move-backs it last saw: a pair image moved back to device
/// memory holds nothing, so the next frame's estimate stands alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistoryTrack {
    pub seen: i32,
    pub valid: bool,
}

impl HistoryTrack {
    pub fn follow(&mut self, dev: &impl PassDevice, h0: ImageId, h1: ImageId) {
        if dev.moved_back(&mut self.seen, &[h0, h1]) {
            self.valid = false;
        }
    }
}

/// Everything the pass holds on one device; replaced whole when the device is.
pub struct SsaoState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    progs: [Program; SLOTS],
    ubo: BufferId,
    /// The sampler the accumulator blends the history through, filtered: the reprojected spot lands between
    /// texels. Null after a refusal (`linear_refused`): the pass is then single-frame.
    linear: SamplerId,
    linear_refused: bool,
    /// The raw estimate (on the small alias lane) and the blurred one; the raw stage writes `out` itself when
    /// there is no blur, so the next reader finds one name either way.
    raw: ImageId,
    out: ImageId,
    /// The half-resolution depth copy under `post.halfres`.
    half_depth: ImageId,
    /// The accumulator's pair, Rg16F (visibility, view distance): `hist_at` names the one last frame wrote.
    /// Neither is aliased -- a later frame reads them.
    hist: [ImageId; 2],
    hist_at: usize,
    track: HistoryTrack,
    /// The unjittered view-projection the first view of the last frame recorded under, and that frame's number.
    prev_vp_clean: [f32; 16],
    prev_seq: i32,
    w: i32,
    h: i32,
    src_w: i32,
    src_h: i32,
    half: bool,
    runs: i32,
    accum_runs: i32,
    /// The frame whose estimate is in the visibility image; -1 = none.
    live_frame: i32,
    failed: bool,
    said: bool,
    accumulated: bool,
}

impl SsaoState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [Program::Wanted; SLOTS],
            ubo: BufferId(0),
            linear: SamplerId(0),
            linear_refused: false,
            raw: ImageId(0),
            out: ImageId(0),
            half_depth: ImageId(0),
            hist: [ImageId(0); 2],
            hist_at: 0,
            track: HistoryTrack { seen: 0, valid: false },
            prev_vp_clean: IDENTITY,
            prev_seq: -2,
            w: 0,
            h: 0,
            src_w: 0,
            src_h: 0,
            half: false,
            runs: 0,
            accum_runs: 0,
            live_frame: -1,
            failed: false,
            said: false,
            accumulated: false,
        }
    }

    /// A different device: the ids held belong to the old one (gone, or another's), so start over without
    /// destroying them.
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

    /// The slots this frame draws with that were never loaded.
    fn need(&self, blur: bool, half: bool) -> u8 {
        let wanted = [true, blur, true, half];
        let mut need = 0u8;
        for (i, p) in self.progs.iter().enumerate() {
            if wanted[i] && *p == Program::Wanted {
                need |= 1 << i;
            }
        }
        need
    }

    /// Loads one slot from the shim's SPIR-V. `last`: the shim has no other text to try for it (an override
    /// that failed falls back to the embedded stage first), so a refusal is final and said.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        let Some((kind, label)) = slot_program(slot) else { return status::BAD_SLOT };
        let p = &mut self.progs[slot as usize];
        let code = crate::device::load_program(dev, p, kind, a, b, label);
        if code == 0 {
            return 0;
        }
        if !last {
            *p = Program::Wanted;
            return code;
        }
        match slot {
            SLOT_VISIBILITY => {
                self.failed = true;
                global_always(
                    "SsaoPassVk: the visibility pipeline was REFUSED (logged above) -- the pass stands down on this \
                     device; the ambient term keeps the material AO alone",
                );
            }
            SLOT_BLUR => global_always(
                "SsaoPassVk: the blur did not build -- visibility ships unblurred (the 4x4 pattern will show)",
            ),
            SLOT_ACCUMULATE => global_always(
                "SsaoPassVk: the accumulator did not build -- visibility is single-frame, so one slice per frame \
                 shows its pattern (/ao dirs 3 steps 3 trades frame rate for density)",
            ),
            _ => global_always(
                "SsaoPassVk: the half-depth copy did not build -- the half-resolution stages read the full depth",
            ),
        }
        code
    }

    /// Drops the pipelines (a shader reload) and lifts a stand-down, keeping the targets, block and history.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.failed = false;
    }

    fn drop_targets(&mut self, dev: &impl PassDevice) {
        for id in [self.raw, self.out, self.half_depth, self.hist[0], self.hist[1]] {
            dev.drop_image(id);
        }
        self.raw = ImageId::NULL;
        self.out = ImageId::NULL;
        self.half_depth = ImageId::NULL;
        self.hist = [ImageId::NULL; 2];
        self.w = 0;
        self.h = 0;
    }

    /// The block buffer and the history's sampler, made once per device.
    fn ensure_shared(&mut self, dev: &impl PassDevice, last_try: bool) -> Result<(), Made> {
        if self.ubo.is_null() {
            let d = BufferDescFfi {
                bytes: BLOCK_BYTES as i64,
                usage: BufferUse::UNIFORM.bits(),
                memory: MemoryKind::Upload as u8,
                ..BufferDescFfi::default()
            };
            self.ubo = dev.buffer(&d, "vk ssao block", last_try).map_err(|r| Made::of(r, last_try))?;
        }
        if self.linear.is_null() && !self.linear_refused {
            let d = SamplerDescFfi {
                min: Filter::Linear as u8,
                mag: Filter::Linear as u8,
                mip: MipMode::None as u8,
                wrap: Wrap::Clamp as u8,
                compare: SAMPLER_UNSET,
                wrap_t: SAMPLER_UNSET,
                aniso: 1.0,
                ..SamplerDescFfi::default()
            };
            match dev.sampler(&d) {
                Ok(s) => self.linear = s,
                Err(_) => {
                    self.linear_refused = true;
                    global_always("SsaoPassVk: the history sampler was REFUSED -- visibility is single-frame");
                }
            }
        }
        Ok(())
    }

    /// The visibility targets at the extent this frame wants. `Ok(false)` for an empty viewport.
    /// ponytail: one set at one extent, so two world views of different sizes in one present remake all of them
    /// per view; give the pass a target set per view slot to lift it.
    fn targets(&mut self, dev: &impl PassDevice, src_w: i32, src_h: i32, half: bool, last_try: bool) -> Result<bool, Made> {
        let (w, h) = (target_side(src_w, half), target_side(src_h, half));
        if !self.out.is_null()
            && (w, h, src_w, src_h, half) == (self.w, self.h, self.src_w, self.src_h, self.half)
        {
            return Ok(true);
        }
        if w <= 0 || h <= 0 || src_w <= 0 || src_h <= 0 {
            return Ok(false);
        }
        self.drop_targets(dev);
        self.track.valid = false;
        self.accumulated = false;
        let colour = (ImageUse::SAMPLED | ImageUse::COLOR_TARGET).bits();
        let made = (|| {
            keep(&mut self.raw, image(dev, Format::R8, colour, w, h, "vk ssao raw", crate::LANE_SMALL, last_try))?;
            keep(&mut self.out, image(dev, Format::R8, colour, w, h, "vk ssao out", "", last_try))?;
            if half {
                // half-res raw depth so both stages' textureSize(uDepth, 0) == sz fast path match
                let storage = (ImageUse::SAMPLED | ImageUse::STORAGE).bits();
                match image(dev, Format::R32F, storage, w, h, "vk ssao half depth", "", last_try) {
                    Ok(id) => self.half_depth = id,
                    Err(r) if Made::of(r, last_try) == Made::Room => return Err(r),
                    // Only a speed-up: without it the stages read full depth, so a final refusal degrades the
                    // pass instead of standing it down. Logged once, at this extent; a resize tries again.
                    Err(_) => global_always(&format!(
                        "SsaoPassVk: the {w}x{h} half-res depth copy was REFUSED (logged above) -- the half-res \
                         stages read full depth"
                    )),
                }
            }
            // full-res (upsampled here rather than in every lit fragment) and read a frame later: no alias lane
            keep(&mut self.hist[0], image(dev, Format::Rg16F, colour, src_w, src_h, "vk ssao history 0", "", last_try))?;
            keep(&mut self.hist[1], image(dev, Format::Rg16F, colour, src_w, src_h, "vk ssao history 1", "", last_try))?;
            Ok(())
        })();
        if let Err(r) = made {
            // Every target made so far goes back: a half set is never kept.
            self.drop_targets(dev);
            let m = Made::of(r, last_try);
            if m == Made::Refused {
                self.failed = true;
                global_always(&format!(
                    "SsaoPassVk: a {w}x{h} visibility or {src_w}x{src_h} history target was REFUSED (logged above) \
                     -- the pass stands down on this device"
                ));
            }
            return Err(m);
        }
        (self.w, self.h, self.src_w, self.src_h, self.half) = (w, h, src_w, src_h, half);
        global_info(&format!(
            "SsaoPassVk: visibility targets {w}x{h} R8, history {src_w}x{src_h} Rg16F{}",
            if half {
                format!(" -- HALF of the {src_w}x{src_h} frame (post.halfres), accumulated bilaterally to full resolution")
            } else {
                alloc::string::String::new()
            }
        ));
        Ok(true)
    }

    /// The frame's estimate, recorded into the shared encoder for the shim to splice in.
    pub fn record(&mut self, dev: &impl PassDevice, f: &SsaoFrame, k: &Knobs, out: &mut SsaoOut) {
        *out = SsaoOut::default();
        self.adopt(dev.key());
        self.live_frame = -1;
        self.accumulated = false;
        if !should_run(self.failed, f.active != 0, f.depth_filled != 0, f.depth.is_null()) {
            out.status = status::IDLE;
            return;
        }
        let half = k.half;
        let need = self.need(k.blur, half);
        if need != 0 {
            out.status = status::NEED_PROGRAMS;
            out.need = need;
            return;
        }
        let Some(vis) = self.progs[SLOT_VISIBILITY as usize].id() else {
            out.status = status::FAILED;
            return;
        };
        let last_try = f.last_try != 0;
        let shared = self.ensure_shared(dev, last_try);
        let shaped = shared.and_then(|()| self.targets(dev, f.vw, f.vh, half, last_try));
        match shaped {
            Ok(true) => {}
            Ok(false) => {
                out.status = status::IDLE;
                return;
            }
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                if !self.failed {
                    self.failed = true;
                    global_always("SsaoPassVk: the block buffer was REFUSED (logged above) -- the pass stands down on this device");
                }
                out.status = status::FAILED;
                return;
            }
        }
        self.track.follow(dev, self.hist[0], self.hist[1]);

        let seq = f.seq;
        let inv = mat4_invert(&f.vp);
        let first = first_view_of_frame(self.prev_seq, seq);
        let accum_prog = self.progs[SLOT_ACCUMULATE as usize].id().filter(|_| !self.linear.is_null());
        let accum = accumulates(accum_prog.is_some(), inv.is_some(), first);
        let block = SsaoBlock {
            proj: f.proj,
            // this frame's ndc straight into the previous frame's clip space: row-vector order, so the inverse first
            reproj: match inv {
                Some(inv) if accum => mat4_mul(&inv, &self.prev_vp_clean),
                _ => IDENTITY,
            },
            rt: [1.0 / self.w as f32, 1.0 / self.h as f32, self.w as f32, self.h as f32],
            jitter: f.jitter,
            radius: k.radius,
            power: k.strength * f.strength,
            // the cap is a SCREEN reach, so it halves with the target
            max_px: if half { k.max_px * 0.5 } else { k.max_px },
            weight: if history_continues(accum, self.track.valid, self.prev_seq, seq) { HISTORY_WEIGHT } else { 0.0 },
            dirs: k.dirs,
            steps: k.steps,
            frame: noise_frame(accum, seq),
        };
        let blur = if k.blur { self.progs[SLOT_BLUR as usize].id() } else { None };
        let half_depth = self.progs[SLOT_HALF_DEPTH as usize].id().filter(|_| half && !self.half_depth.is_null());
        let (rx, ry) = if half { (f.vx / 2, f.vy / 2) } else { (f.vx, f.vy) };
        let rect = Rect { x: rx, y: ry, w: self.w, h: self.h };
        let full = Rect { x: f.vx, y: f.vy, w: self.src_w, h: self.src_h };
        let (read, write) = (self.hist[self.hist_at], self.hist[self.hist_at ^ 1]);
        let mut binds = 0;
        let bytes = encoded::record(|e| {
            let ubo = [ubo_binding(self.ubo)];
            e.update_buffer(self.ubo, 0, &block_bytes(&block));
            let mut stage_depth = f.depth;
            if let Some(cs) = half_depth {
                e.set_pipeline(cs);
                binds += 1;
                let sampled = [ImageBinding { slot: TEX_DEPTH, image: f.depth, ..ImageBinding::default() }];
                let storage = [ImageBinding { slot: 0, image: self.half_depth, ..ImageBinding::default() }];
                e.bind_set(0, &Bindings { sampled: &sampled, storage_images: &storage, ..Bindings::default() });
                e.dispatch(groups(self.w), groups(self.h), 1);
                e.read_images(&[self.half_depth], Access::SampledRead);
                stage_depth = self.half_depth;
            }
            binds += encode_stages(e, vis, blur, self.raw, self.out, stage_depth, rect, &ubo);
            if let (true, Some(acc)) = (accum, accum_prog) {
                binds += encode_accum(e, acc, write, self.out, read, f.depth, self.linear, full, &ubo);
            }
        });
        let Some(bytes) = bytes else {
            out.status = status::FAILED;
            return;
        };
        if accum {
            self.hist_at ^= 1;
            self.track.valid = true;
            self.accumulated = true;
            self.accum_runs += 1;
        } else if first {
            self.track.valid = false;
        }
        // Order: only the view that may accumulate publishes the camera its history was seen through, so a later
        // view of the same present cannot hand the next present its own camera to reproject the first view's through.
        if first {
            self.prev_vp_clean = f.vp_clean;
            self.prev_seq = seq;
        }
        self.half = half;
        self.live_frame = seq;
        self.runs += 1;
        if !self.said {
            self.said = true;
            let (w, h, sw, sh) = (self.w, self.h, self.src_w, self.src_h);
            global_always(&format!(
                "SsaoPassVk: LIVE -- horizon visibility at {w}x{h}{}{}{}",
                if half { format!(" (HALF of {sw}x{sh})") } else { alloc::string::String::new() },
                if blur.is_some() { ", blurred" } else { ", unblurred" },
                if accum {
                    format!(
                        ", accumulated over a full-res {sw}x{sh} Rg16F history pair at {HISTORY_WEIGHT:.2} (reprojected \
                         through the camera; a mover's own occlusion lags where the depth test keeps it)"
                    )
                } else {
                    alloc::string::String::from(", single-frame (the accumulator did not run)")
                }
            ));
        }
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
        out.binds = binds;
    }

    /// What the lit stage reads in frame `seq`.
    pub fn view(&self, seq: i32) -> SsaoView {
        let live = self.live_frame == seq;
        SsaoView {
            live: live as u8,
            half: (live && self.half && !self.accumulated) as u8,
            _pad: [0; 2],
            visibility: if self.accumulated { self.hist[self.hist_at] } else { self.out },
        }
    }

    /// The world edge (an area transition) and a camera cut: the history is another place's.
    pub fn revoke(&mut self) {
        self.track.valid = false;
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    /// The `[alloy]` period term, and the counters start over.
    pub fn stats(&mut self, frames: i32, out: &mut TextOut<'_>) {
        use core::fmt::Write;
        let (n, a) = (self.runs, self.accum_runs);
        self.runs = 0;
        self.accum_runs = 0;
        let per = frames.max(1) as f32;
        let _ = if self.failed {
            out.write_str("ao FAILED")
        } else if n == 0 {
            out.write_str("ao idle")
        } else {
            let _ = write!(out, "ao {:.2} runs/frame at {}x{}", n as f32 / per, self.w, self.h);
            if self.half {
                let _ = write!(out, " (half of {}x{})", self.src_w, self.src_h);
            }
            if a != 0 { write!(out, " ({:.2} accumulated)", a as f32 / per) } else { Ok(()) }
        };
    }
}

fn ubo_binding(buffer: BufferId) -> BufferBinding {
    BufferBinding { slot: UBO_SLOT, buffer, offset: 0, bytes: 0 }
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
    fmt: Format,
    usage: u16,
    w: i32,
    h: i32,
    label: &str,
    alias: &str,
    last_try: bool,
) -> cx_vk::error::Outcome<ImageId> {
    let d = ImageDescFfi { kind: ImageKind::Tex2D as u8, fmt: fmt as u8, usage, w, h, d: 1, mips: 1, layers: 1, samples: 1 };
    dev.image(&d, label, alias, last_try)
}

/// The program each slot holds and its label.
fn slot_program(slot: u8) -> Option<(ProgramKind, &'static str)> {
    Some(match slot {
        SLOT_VISIBILITY => (ProgramKind::Fullscreen(Format::R8 as u8), "vk SSAO visibility"),
        SLOT_BLUR => (ProgramKind::Fullscreen(Format::R8 as u8), "vk SSAO blur"),
        SLOT_ACCUMULATE => (ProgramKind::Fullscreen(Format::Rg16F as u8), "vk SSAO accumulate"),
        SLOT_HALF_DEPTH => (ProgramKind::Compute, "vk ssao half depth"),
        _ => return None,
    })
}

/// Makes a slot's pipeline for a caller that owns it (the GPU goldens drive the stages by hand).
pub fn build(dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8]) -> Option<PipelineId> {
    let (kind, label) = slot_program(slot)?;
    let mut p = Program::Wanted;
    crate::device::load_program(dev, &mut p, kind, a, b, label);
    p.id()
}

/// One full-screen stage into `target`, which it overwrites whole. Returns the sets bound.
fn stage(e: &mut Encoder, target: ImageId, p: PipelineId, rect: Rect, ubo: &[BufferBinding], sampled: &[ImageBinding]) -> i32 {
    let color = ColorAttachment {
        image: target,
        load: LoadOp::DontCare as u8,
        store: StoreOp::Store as u8,
        ..ColorAttachment::default()
    };
    e.begin_render_pass(&[color], None);
    e.set_pipeline(p);
    e.set_viewport(rect);
    e.bind_set(0, &Bindings { uniforms: ubo, sampled, ..Bindings::default() });
    e.draw(3, 1, 0, 0);
    e.end_render_pass();
    1
}

/// The raw stage, then the blur when there is one; `target` takes the last of them. The blur runs BEFORE the
/// accumulator: it folds the Bayer pattern away, and the accumulator's 3x3 clamp needs a neighbourhood that
/// means something. Returns the sets bound.
#[allow(clippy::too_many_arguments)]
pub fn encode_stages(
    e: &mut Encoder,
    vis: PipelineId,
    blur: Option<PipelineId>,
    raw: ImageId,
    target: ImageId,
    depth: ImageId,
    rect: Rect,
    ubo: &[BufferBinding],
) -> i32 {
    let d = ImageBinding { slot: TEX_DEPTH, image: depth, ..ImageBinding::default() };
    match blur {
        None => stage(e, target, vis, rect, ubo, &[d]),
        Some(b) => {
            let src = ImageBinding { slot: TEX_SRC, image: raw, ..ImageBinding::default() };
            stage(e, raw, vis, rect, ubo, &[d]) + stage(e, target, b, rect, ubo, &[d, src])
        }
    }
}

/// The accumulator alone, over `src` and `hist` into `write`. Returns the sets bound.
#[allow(clippy::too_many_arguments)]
pub fn encode_accum(
    e: &mut Encoder,
    accum: PipelineId,
    write: ImageId,
    src: ImageId,
    hist: ImageId,
    depth: ImageId,
    linear: SamplerId,
    rect: Rect,
    ubo: &[BufferBinding],
) -> i32 {
    let sampled = [
        ImageBinding { slot: TEX_DEPTH, image: depth, ..ImageBinding::default() },
        ImageBinding { slot: TEX_SRC, image: src, ..ImageBinding::default() },
        ImageBinding { slot: TEX_HIST, image: hist, sampler: linear, mip: 0 },
    ];
    stage(e, write, accum, rect, ubo, &sampled)
}

/// The golden's helpers: `encode_stages` / `encode_accum` into the shared encoder with a block buffer on
/// the pass's slot, for the shim to splice. Returns the byte count, or 0 when refused.
pub fn encode_stages_shared(vis: PipelineId, blur: PipelineId, raw: ImageId, target: ImageId, depth: ImageId, rect: Rect, ubo: BufferId) -> usize {
    let blur = if blur.is_null() { None } else { Some(blur) };
    encoded::record(|e| {
        encode_stages(e, vis, blur, raw, target, depth, rect, &[ubo_binding(ubo)]);
    })
    .unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
pub fn encode_accum_shared(
    accum: PipelineId,
    write: ImageId,
    src: ImageId,
    hist: ImageId,
    depth: ImageId,
    linear: SamplerId,
    rect: Rect,
    ubo: BufferId,
) -> usize {
    encoded::record(|e| {
        encode_accum(e, accum, write, src, hist, depth, linear, rect, &[ubo_binding(ubo)]);
    })
    .unwrap_or(0)
}

/// The lifetime owner: one SSAO pass per process, keyed by device.
pub static SSAO: SpinMutex<SsaoState> = SpinMutex::new(SsaoState::fresh(0));

#[cfg(test)]
mod tests;
