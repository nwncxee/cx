//! The camera velocity on Vulkan, and the camera history every velocity pass reprojects through: once per frame
//! the previous frame's unjittered view-projection is handed out and this frame's queued, so a pixel whose model
//! matrix did not move is exact and the mover, grass, weather and particle sweeps the shim records after this pass
//! correct the rest. Convention: `prev - cur`, in RENDER pixels, y-up, UNJITTERED, so a still camera under TAA
//! paints exactly zero. The C# side (`managed/Alloy/Pass/MotionVectors.cs`) compiles the stage Rust asks for and
//! splices what [`MotionState::record`] encodes ahead of its sweeps; TAA and FSR read the target.
//!
//! The history belongs to the area, as the C# `AreaSlot` did: every call carries the shim's `AreaClock.Epoch`, and a
//! new epoch starts the history over before it is read.
//!
//! Decisions that are integers and booleans live in `cx_core::alloy::pass::motion` (Verus).

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::motion::{field_prev_clock, field_takes, rolls};
use cx_core::alloy::tails::core_math::{mat4_invert, mat4_mul};
use cx_core::math::scalar::abs_f32;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::error::TextOut;
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::types::{
    BufferBinding, BufferDescFfi, BufferId, BufferUse, ColorAttachment, Format, ImageBinding, ImageDescFfi, ImageId,
    ImageKind, ImageUse, LoadOp, MemoryKind, PipelineId, Rect, StoreOp,
};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// The one program slot, the bit it sets in [`MotionOut::need`] and the `slot` of `cxrs_alloy_program_load`.
pub const SLOT_CAMERA: u8 = 0;

/// The `layout(binding)` of the depth the stage reads (`cx_motioncam_f.glsl`).
const TEX_DEPTH: u32 = 0;
/// The `CxMotionCam` block's binding (C# `UboSlots.MotionCam`).
const UBO_SLOT: u32 = 3;

/// The alias lane the velocity target shares (C# `AliasLanes.Record`): TAA and FSR read it inside the frame only.
const LANE_RECORD: &str = "lane record";

/// The `CxMotionCam` block as std140 lays it out: this frame's inverse view-projection folded into last frame's
/// (row-major `System.Numerics` order, which the GLSL's column-major `uReproj * ndc` reads as the row-vector
/// product), the render size, and this frame's jitter in NDC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct MotionBlock {
    pub reproj: [f32; 16],
    pub size: [f32; 2],
    pub jitter: [f32; 2],
}

/// The uniform buffer's size: the block, already a multiple of std140's 16 bytes.
pub const BLOCK_BYTES: usize = 80;
const _: () = assert!(size_of::<MotionBlock>() == BLOCK_BYTES);

pub const IDENTITY: [f32; 16] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

/// The camera-steadiness threshold: a view-projection whose largest element moved by no more is a still frame.
const STILL: f32 = 1e-6;

/// One frame's inputs, from the shim (C# mirror `RustAlloyMotionFrame`). Matrices are row-major
/// `System.Numerics` order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct MotionFrame {
    /// `AreaClock.Epoch`: a new one starts the history over.
    pub epoch: u64,
    /// `AlloyRenderer.FrameSeq`.
    pub seq: i32,
    /// The frame's finished depth, sampled.
    pub depth: ImageId,
    /// The render size: the velocity target's extent.
    pub w: i32,
    pub h: i32,
    /// `AlloyRenderer.TimeOfDay`: the world clock the grass sway runs on.
    pub clock: i32,
    /// The shim's last try after evicting: a create may spill to system RAM instead of refusing for room.
    pub last_try: u8,
    pub _pad: [u8; 3],
    /// This frame's projection jitter in NDC (0 when nothing jitters).
    pub jitter: [f32; 2],
    /// This frame's jittered view-projection, which the depth unprojects through...
    pub vp: [f32; 16],
    /// ...and its unjittered one, which the next frame reprojects into.
    pub vp_clean: [f32; 16],
}

/// What [`MotionState::record`] answers (C# mirror `RustAlloyMotionOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct MotionOut {
    /// A [`crate::status`] code.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: a bit per slot (`1 << SLOT_*`) the shim should load.
    pub need: u8,
    /// [`status::RECORDED`]: the view-projection would not invert, so the target was cleared to zero motion
    /// rather than reprojected, and the sweeps (which project through it) have nothing to add.
    pub cleared: u8,
    pub _pad: u8,
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
    /// Descriptor sets bound, for the shim's per-frame bind tally.
    pub binds: i32,
    /// The velocity target the sweeps draw over.
    pub vel: ImageId,
    /// The world clock of the frame this frame's field reprojects against: what the grass sweep evaluates the
    /// analytic sway at to put last frame's blade back.
    pub field_clock: i32,
    /// The previous frame's clean view-projection, which the sweeps reproject through.
    pub prev: [f32; 16],
}

/// The camera history of one area (the C# `MotionHistoryArea`): zeroed at every area edge and on a revoke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct History {
    pub prev_vp: [f32; 16],
    pub has_prev: bool,
    pub has_last_seq: bool,
    pub last_seq: i32,
    /// This frame's clean camera, waiting for the frame's consumers: adopted once, by [`MotionState::roll`].
    pub pending_prev: [f32; 16],
    pub has_pending: bool,
    pub pending_seq: i32,
    /// This frame's world clock, kept so the next frame has one to be the previous of.
    pub clock: i32,
    /// The world clock of the frame `field_prev_vp` came from.
    pub field_prev_clock: i32,
    pub has_clock: bool,
    pub has_clock_seq: bool,
    pub clock_seq: i32,
}

impl History {
    /// The zeroed history, as C#'s `default` was: matrices of zeros until a frame writes them.
    pub const ZERO: History = History {
        prev_vp: [0.0; 16],
        has_prev: false,
        has_last_seq: false,
        last_seq: 0,
        pending_prev: [0.0; 16],
        has_pending: false,
        pending_seq: 0,
        clock: 0,
        field_prev_clock: 0,
        has_clock: false,
        has_clock_seq: false,
        clock_seq: 0,
    };

    /// Adopt this frame's clean view-projection as the next frame's history, once per frame.
    pub fn roll(&mut self) {
        if rolls(self.has_pending, self.has_last_seq, self.last_seq, self.pending_seq) {
            self.prev_vp = self.pending_prev;
            self.last_seq = self.pending_seq;
            self.has_last_seq = true;
        }
        self.has_pending = false;
    }

    /// Adopt the camera and world clock this frame's field is reprojected against, ONCE per frame, so a second
    /// armed pass re-takes neither after the roll advanced the camera. A reset frame, and the frame the clock
    /// wraps on, take a zero step rather than a whole sway period.
    pub fn note_field(&mut self, clock: i32, seq: i32) {
        if !field_takes(self.has_clock_seq, self.clock_seq, seq) {
            return;
        }
        self.has_clock_seq = true;
        self.clock_seq = seq;
        self.field_prev_clock = field_prev_clock(self.has_clock, self.clock, clock);
        self.clock = clock;
        self.has_clock = true;
    }

    /// Note this frame's camera: the history is seeded on the first, the field taken, and the clean camera
    /// queued for the roll. Returns the previous frame's camera.
    pub fn note(&mut self, vp_clean: &[f32; 16], clock: i32, seq: i32) -> [f32; 16] {
        if !self.has_prev {
            self.prev_vp = *vp_clean;
            self.has_prev = true;
        }
        self.note_field(clock, seq);
        self.pending_prev = *vp_clean;
        self.pending_seq = seq;
        self.has_pending = true;
        self.prev_vp
    }
}

/// The period's camera-steadiness term: how many frames the view-projection changed at all, and the largest
/// element change. Session state, not the area's.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CameraStats {
    last: [f32; 16],
    seq: i32,
    moved: i32,
    still: i32,
    max: f32,
}

impl CameraStats {
    const FRESH: CameraStats = CameraStats { last: [0.0; 16], seq: -1, moved: 0, still: 0, max: 0.0 };

    fn note(&mut self, vp_clean: &[f32; 16], seq: i32) {
        if seq == self.seq {
            return;
        }
        if self.seq >= 0 {
            let mut m = 0.0f32;
            for (a, b) in vp_clean.iter().zip(self.last.iter()) {
                let d = abs_f32(a - b);
                if d > m {
                    m = d;
                }
            }
            if m > STILL {
                self.moved += 1;
                if m > self.max {
                    self.max = m;
                }
            } else {
                self.still += 1;
            }
        }
        self.last = *vp_clean;
        self.seq = seq;
    }
}

/// The pass's device objects (replaced whole with the device) and the history (which outlives a device: it
/// is the area's).
pub struct MotionState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    prog: Program,
    ubo: BufferId,
    vel: ImageId,
    w: i32,
    h: i32,
    /// The extent a create was refused at for good: not asked again until the extent or the programs change.
    refused_at: (i32, i32),
    failed: bool,
    epoch: u64,
    hist: History,
    cam: CameraStats,
    runs: i32,
    cleared: i32,
}

impl MotionState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            prog: Program::Wanted,
            ubo: BufferId(0),
            vel: ImageId(0),
            w: 0,
            h: 0,
            refused_at: (0, 0),
            failed: false,
            epoch: 0,
            hist: History::ZERO,
            cam: CameraStats::FRESH,
            runs: 0,
            cleared: 0,
        }
    }

    /// A different device: the ids held belong to the old one, so start over without destroying them. The
    /// history and the period's counts are not the device's and stay.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self { epoch: self.epoch, hist: self.hist, cam: self.cam, runs: self.runs, cleared: self.cleared, ..Self::fresh(key) };
        }
    }

    /// The device was destroyed: nothing held on it is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    /// The area's history, started over when `epoch` is not the one it was written in.
    pub fn history(&mut self, epoch: u64) -> &mut History {
        if self.epoch != epoch {
            self.epoch = epoch;
            self.hist = History::ZERO;
        }
        &mut self.hist
    }

    /// Adopt this frame's clean camera as the next frame's history, once per frame (the shim calls it after the
    /// frame's last velocity consumer).
    pub fn roll(&mut self, epoch: u64) {
        self.history(epoch).roll();
    }

    /// A world edge or a camera cut: the next frame paints zero motion.
    pub fn revoke(&mut self) {
        self.hist = History::ZERO;
    }

    /// Loads the slot from the shim's SPIR-V. `last`: the shim has no other text to try, so a refusal is final.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot != SLOT_CAMERA {
            return status::BAD_SLOT;
        }
        let code = crate::device::load_program(dev, &mut self.prog, ProgramKind::Fullscreen(Format::Rg16F as u8), a, b, "vk camera velocity");
        if code == 0 {
            return 0;
        }
        if !last {
            self.prog = Program::Wanted;
            return code;
        }
        self.failed = true;
        global_always(
            "PostStack: the Vulkan velocity pass did not build (logged above) -- TAA and FSR sit the session out and the \
             frame draws unjittered",
        );
        code
    }

    /// Drops the pipeline (a shader reload) and lifts a stand-down, keeping the target and the history.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.prog.drop_on(dev);
        self.failed = false;
        self.refused_at = (0, 0);
    }

    fn ensure(&mut self, dev: &impl PassDevice, w: i32, h: i32, last_try: bool) -> Result<(), Made> {
        if self.ubo.is_null() {
            let d = BufferDescFfi {
                bytes: BLOCK_BYTES as i64,
                usage: BufferUse::UNIFORM.bits(),
                memory: MemoryKind::Upload as u8,
                ..BufferDescFfi::default()
            };
            self.ubo = dev.buffer(&d, "vk velocity block", last_try).map_err(|r| Made::of(r, last_try))?;
        }
        if !self.vel.is_null() && (self.w, self.h) == (w, h) {
            return Ok(());
        }
        dev.drop_image(self.vel);
        self.vel = ImageId::NULL;
        let d = ImageDescFfi {
            kind: ImageKind::Tex2D as u8,
            fmt: Format::Rg16F as u8,
            usage: (ImageUse::SAMPLED | ImageUse::COLOR_TARGET).bits(),
            w,
            h,
            d: 1,
            mips: 1,
            layers: 1,
            samples: 1,
        };
        self.vel = dev.image(&d, "vk velocity", LANE_RECORD, last_try).map_err(|r| Made::of(r, last_try))?;
        (self.w, self.h) = (w, h);
        Ok(())
    }

    /// The camera velocity into the render-size target, recorded into the shared encoder for the shim to splice
    /// ahead of its sweeps. A view-projection that will not invert clears the target to zero motion for the frame
    /// (and queues no camera): TAA and FSR carry on rather than stand down over one degenerate frame.
    pub fn record(&mut self, dev: &impl PassDevice, f: &MotionFrame, out: &mut MotionOut) {
        *out = MotionOut::default();
        self.adopt(dev.key());
        if self.failed {
            out.status = status::FAILED;
            return;
        }
        if f.w <= 0 || f.h <= 0 || f.depth.is_null() {
            out.status = status::IDLE;
            return;
        }
        if self.prog == Program::Wanted {
            out.status = status::NEED_PROGRAMS;
            out.need = 1 << SLOT_CAMERA;
            return;
        }
        let Some(pipe) = self.prog.id() else {
            out.status = status::FAILED;
            return;
        };
        if self.refused_at == (f.w, f.h) {
            out.status = status::FAILED;
            return;
        }
        match self.ensure(dev, f.w, f.h, f.last_try != 0) {
            Ok(()) => {}
            Err(Made::Room) => {
                out.status = status::NEED_ROOM;
                return;
            }
            Err(Made::Refused) => {
                self.refused_at = (f.w, f.h);
                global_always(&format!(
                    "PostStack: the {}x{} velocity target or its block was REFUSED (logged above) -- TAA and FSR go \
                     without it at this size",
                    f.w, f.h
                ));
                out.status = status::FAILED;
                return;
            }
        }
        let inv = mat4_invert(&f.vp);
        let epoch = f.epoch;
        let prev = match inv {
            Some(_) => self.history(epoch).note(&f.vp_clean, f.clock, f.seq),
            None => self.history(epoch).prev_vp,
        };
        if inv.is_some() {
            self.cam.note(&f.vp_clean, f.seq);
        }
        let (vel, rect) = (self.vel, Rect { x: 0, y: 0, w: f.w, h: f.h });
        let mut binds = 0;
        let bytes = match inv {
            Some(inv) => {
                let block = MotionBlock {
                    reproj: mat4_mul(&inv, &prev),
                    size: [f.w as f32, f.h as f32],
                    jitter: f.jitter,
                };
                encoded::record(|e| binds = encode(e, pipe, self.ubo, &block, vel, f.depth, rect))
            }
            None => encoded::record(|e| clear(e, vel)),
        };
        let Some(bytes) = bytes else {
            out.status = status::FAILED;
            return;
        };
        if inv.is_some() {
            self.runs += 1;
        } else {
            self.cleared += 1;
        }
        *out = MotionOut {
            status: status::RECORDED,
            need: 0,
            cleared: u8::from(inv.is_none()),
            _pad: 0,
            bytes: bytes as i32,
            binds,
            vel,
            field_clock: self.history(epoch).field_prev_clock,
            prev,
        };
    }

    /// The velocity pass did not build: TAA and FSR sit the session out.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// The `[alloy]` period term, and the counters start over. Returns whether the pass was idle all period
    /// (the shim then adds no mover term).
    pub fn stats(&mut self, frames: i32, out: &mut TextOut<'_>) -> bool {
        use core::fmt::Write;
        let n = self.runs;
        let c = self.cam;
        let cleared = self.cleared;
        self.runs = 0;
        self.cleared = 0;
        self.cam.moved = 0;
        self.cam.still = 0;
        self.cam.max = 0.0;
        if n == 0 && cleared == 0 {
            let _ = out.write_str("motion idle");
            return true;
        }
        let per = frames.max(1) as f32;
        let _ = write!(
            out,
            "motion {:.2} runs/frame, camera moved {}/{} frames (max element step {})",
            n as f32 / per,
            c.moved,
            c.moved + c.still,
            G3(c.max)
        );
        if cleared != 0 {
            let _ = write!(out, ", {cleared} cleared (singular view-projection)");
        }
        false
    }
}

/// A float as .NET's `G3` shows it: three significant digits, trailing zeros dropped, exponent form when the
/// exponent is below -5 or at least 3 (Rust spells the exponent `1.23E3` where .NET writes `1.23E+03`).
struct G3(f32);

impl core::fmt::Display for G3 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let v = self.0;
        if v == 0.0 || !v.is_finite() {
            return write!(f, "{v}");
        }
        let mut mag = 0i32;
        let mut s = abs_f32(v);
        while s >= 10.0 {
            s /= 10.0;
            mag += 1;
        }
        while s < 1.0 {
            s *= 10.0;
            mag -= 1;
        }
        if !(-5..3).contains(&mag) {
            return write!(f, "{v:.2E}");
        }
        let places = (2 - mag) as usize;
        let mut buf = [0u8; 48];
        let mut w = TextBuf { b: &mut buf, n: 0 };
        let _ = core::fmt::write(&mut w, format_args!("{v:.places$}"));
        let n = w.n;
        let t = core::str::from_utf8(&buf[..n]).unwrap_or("");
        let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.') } else { t };
        f.write_str(t)
    }
}

struct TextBuf<'a> {
    b: &'a mut [u8],
    n: usize,
}

impl core::fmt::Write for TextBuf<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.n + s.len();
        if end > self.b.len() {
            return Err(core::fmt::Error);
        }
        self.b[self.n..end].copy_from_slice(s.as_bytes());
        self.n = end;
        Ok(())
    }
}

/// The camera stage over `depth` into `vel`, which it overwrites whole. Returns the sets bound.
pub fn encode(e: &mut Encoder, pipe: PipelineId, ubo: BufferId, block: &MotionBlock, vel: ImageId, depth: ImageId, rect: Rect) -> i32 {
    e.update_buffer(ubo, 0, bytemuck::bytes_of(block));
    let color = ColorAttachment { image: vel, load: LoadOp::DontCare as u8, store: StoreOp::Store as u8, ..ColorAttachment::default() };
    e.begin_render_pass(&[color], None);
    e.set_pipeline(pipe);
    e.set_viewport(rect);
    // a null sampler binds the set cache's nearest: depth is never filtered
    let sampled = [ImageBinding { slot: TEX_DEPTH, image: depth, ..ImageBinding::default() }];
    let ubos = [BufferBinding { slot: UBO_SLOT, buffer: ubo, offset: 0, bytes: 0 }];
    e.bind_set(0, &Bindings { uniforms: &ubos, sampled: &sampled, ..Bindings::default() });
    e.draw(3, 1, 0, 0);
    e.end_render_pass();
    1
}

/// Zero motion over the whole target, for a frame whose camera will not reproject.
fn clear(e: &mut Encoder, vel: ImageId) {
    let color = ColorAttachment { image: vel, load: LoadOp::Clear as u8, store: StoreOp::Store as u8, ..ColorAttachment::default() };
    e.begin_render_pass(&[color], None);
    e.end_render_pass();
}

/// The lifetime owner: one velocity pass and one camera history per process, the pass keyed by device.
pub static MOTION: SpinMutex<MotionState> = SpinMutex::new(MotionState::fresh(0));

#[cfg(test)]
mod tests;
