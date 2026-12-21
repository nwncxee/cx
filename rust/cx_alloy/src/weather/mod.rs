//! The precipitation cull on Vulkan (`cx_wx_cull`): every frame rain or snow falls on the compute path, one
//! dispatch walks the fall's lattice and one the roof drips', each placing, testing and lighting its drops and
//! keeping those on screen and under open sky as records the draws read indirect.
//!
//! The C# side (`managed/Alloy/AlloyRenderer.VkWeather.cs`) compiles the stage and hands its SPIR-V to
//! [`WeatherState::load_program`], keeps its reflection, writes both dispatches' loose blocks and fills their bindings,
//! draws from the records and the commands, and reads the sampled commands back when their copy lands. This file owns
//! the pipeline, the records, the commands and their readback copy, the command reset, the dispatches, the fall step,
//! the sample period and the record cap's line; the decisions are `cx_core::alloy::pass::weather`'s.
//!
//! The mesh path (task and mesh stages, no records) and the draws themselves are still the shim's.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::light_grid::groups;
use cx_core::alloy::pass::weather::{
    CMD_WORDS, GROUP, REC_CAP, cap_says, cmd_reset, fall_step, next_frame, sample_due, wanted,
};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::error::Refusal;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{BufferDescFfi, BufferId, BufferUse, CopyBufferCmd, MemoryKind};

use crate::device::{Made, PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// The one program slot, its bit in [`WeatherBegin::need`] and the `slot` of `cxrs_alloy_program_load`.
pub const SLOT_CULL: u8 = 0;

/// The bytes of one kept drop's record: five vec4s (`CxWxPlace`).
pub const RECORD_BYTES: i64 = 5 * 16;

/// Both commands' records: the fall's from 0, the drips' from `DRIP_BASE`.
pub const DROPS_BYTES: i64 = 2 * REC_CAP as i64 * RECORD_BYTES;

const CMD_BYTES: i64 = CMD_WORDS as i64 * 4;

/// What [`WeatherState::begin`] answers (C# mirror `RustAlloyWeatherBegin`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct WeatherBegin {
    /// A [`crate::status`] code; [`status::READY`]: the stage and the buffers stand, a cull may record.
    pub status: u8,
    /// [`status::NEED_PROGRAMS`]: the slot's bit (`1 << SLOT_CULL`) the shim should load.
    pub need: u8,
    pub _pad: [u8; 2],
    /// The records the draws read, the commands they draw indirect from, and the commands' readback copy.
    pub drops: BufferId,
    pub cmd: BufferId,
    pub cmd_read: BufferId,
}

/// What [`WeatherState::record`] answers (C# mirror `RustAlloyWeatherOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct WeatherOut {
    pub status: u8,
    pub _pad: [u8; 3],
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
    /// Descriptor sets bound, for the shim's per-frame bind tally.
    pub binds: i32,
    /// Nonzero: this cull copied its commands back under this generation; the shim reads them once the list has
    /// run and hands them to [`WeatherState::sampled`].
    pub sample: i32,
}

/// The cull's state on one device, and the session's sample and step clocks.
pub struct WeatherState {
    /// [`PassDevice::key`] of the device the ids below live on; 0 = none.
    key: usize,
    cull: Program,
    drops: BufferId,
    cmd: BufferId,
    cmd_read: BufferId,
    /// The stage or a buffer was refused for good: nothing falls on the compute path until a shader reload.
    failed: bool,
    /// Culls recorded (`1..=i32::MAX`), the generation whose copy is in flight (0 = none) and the lattice points
    /// that cull walked.
    frames: u32,
    sample_gen: u32,
    sample_walked: u32,
    /// The last landed sample: drops the fall kept of the lattice points it walked; walked 0 is none to say.
    kept: u32,
    walked: u32,
    cap_logged: bool,
    /// The phase the last frame saw, and whether a cull ran then: a frame after none takes no fall step.
    last_phase: f64,
    culled_last: bool,
}

impl WeatherState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            cull: Program::Wanted,
            drops: BufferId::NULL,
            cmd: BufferId::NULL,
            cmd_read: BufferId::NULL,
            failed: false,
            frames: 0,
            sample_gen: 0,
            sample_walked: 0,
            kept: 0,
            walked: 0,
            cap_logged: false,
            last_phase: 0.0,
            culled_last: false,
        }
    }

    /// A different device: the ids held belong to the old one; start over without destroying them. The cap's line
    /// stays said for the session.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            let logged = self.cap_logged;
            *self = Self::fresh(key);
            self.cap_logged = logged;
        }
    }

    /// The device was destroyed: nothing held is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    fn stand_down(&mut self, dev: &impl PassDevice) {
        if !self.failed {
            self.failed = true;
            global_always(
                "AlloyRenderer: the Vulkan weather cull or its buffers were REFUSED (logged above) -- nothing falls on \
                 Vulkan this session",
            );
        }
        for b in [&mut self.drops, &mut self.cmd, &mut self.cmd_read] {
            dev.drop_buffer(*b);
            *b = BufferId::NULL;
        }
    }

    /// Loads the stage from the shim's SPIR-V. `last`: the shim has no other text to try (an override that failed
    /// falls back to the embedded stage first), so a refusal is final and said.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot != SLOT_CULL {
            return status::BAD_SLOT;
        }
        let code = crate::device::load_program(dev, &mut self.cull, ProgramKind::Compute, a, b, "vk weather cull");
        if code == 0 {
            return 0;
        }
        if !last {
            self.cull = Program::Wanted;
            return code;
        }
        self.stand_down(dev);
        code
    }

    /// Drops the pipeline (a shader reload) and lifts a stand-down, keeping the buffers.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.cull.drop_on(dev);
        self.failed = false;
    }

    fn buffer(
        dev: &impl PassDevice,
        id: &mut BufferId,
        bytes: i64,
        usage: BufferUse,
        memory: MemoryKind,
        label: &str,
        last: bool,
    ) -> Result<(), Refusal> {
        if id.is_null() {
            let desc = BufferDescFfi { bytes, usage: usage.bits(), memory: memory as u8, _pad: [0; 6] };
            *id = dev.buffer(&desc, label, last)?;
        }
        Ok(())
    }

    fn buffers(&mut self, dev: &impl PassDevice, last: bool) -> Result<(), Refusal> {
        Self::buffer(dev, &mut self.drops, DROPS_BYTES, BufferUse::STORAGE, MemoryKind::Device, "vk weather drops", last)?;
        let cmd_use = BufferUse::STORAGE | BufferUse::INDIRECT | BufferUse::COPY_DST | BufferUse::COPY_SRC;
        Self::buffer(dev, &mut self.cmd, CMD_BYTES, cmd_use, MemoryKind::Device, "vk weather commands", last)?;
        let label = "vk weather commands readback";
        Self::buffer(dev, &mut self.cmd_read, CMD_BYTES, BufferUse::COPY_DST, MemoryKind::Readback, label, last)
    }

    /// The stage and the buffers on `dev`, made once: [`status::READY`] with the buffers' ids, the slot to load, room
    /// to make (the buffers made so far are kept for the next try), or the stand-down.
    pub fn begin(&mut self, dev: &impl PassDevice, last_try: bool, out: &mut WeatherBegin) {
        *out = WeatherBegin::default();
        self.adopt(dev.key());
        if self.failed {
            out.status = status::FAILED;
            return;
        }
        if self.cull == Program::Wanted {
            out.status = status::NEED_PROGRAMS;
            out.need = 1 << SLOT_CULL;
            return;
        }
        if let Err(r) = self.buffers(dev, last_try) {
            if Made::of(r, last_try) == Made::Room {
                out.status = status::NEED_ROOM;
            } else {
                self.stand_down(dev);
                out.status = status::FAILED;
            }
            return;
        }
        (out.drops, out.cmd, out.cmd_read) = (self.drops, self.cmd, self.cmd_read);
        out.status = status::READY;
    }

    /// Metres the field fell since the last frame's cull at speed 1 (`now` the phase, `wrap` its period); 0 when
    /// `culls` is false or no cull ran last frame. Every frame steps it, culling or not.
    pub fn step(&mut self, now: f64, wrap: f64, culls: bool) -> f32 {
        let d = fall_step(now, self.last_phase, wrap, self.culled_last, culls);
        self.last_phase = now;
        self.culled_last = culls;
        d
    }

    /// Nothing falls this frame: the period line's cull figure goes with it.
    pub fn quiet(&mut self) {
        self.culled_last = false;
        self.walked = 0;
    }

    /// The cull into the shared encoder over the bindings the shim filled: both commands reset, then one dispatch
    /// for the fall's `count` lattice points and one for the `drips` (each skipped at 0), then, on a sampled
    /// frame, the commands copied back. [`status::IDLE`] with nothing to walk, [`status::FAILED`] before a ready
    /// begin.
    pub fn record(&mut self, fall: &Bindings<'_>, drip: &Bindings<'_>, count: i32, drips: i32, out: &mut WeatherOut) {
        *out = WeatherOut::default();
        if count <= 0 && drips <= 0 {
            out.status = status::IDLE;
            return;
        }
        let Some(p) = self.cull.id() else {
            out.status = status::FAILED;
            return;
        };
        if self.failed || self.drops.is_null() || self.cmd.is_null() || self.cmd_read.is_null() {
            out.status = status::FAILED;
            return;
        }
        let frames = next_frame(self.frames);
        let sample = sample_due(frames, self.sample_gen);
        let (cmd, cmd_read) = (self.cmd, self.cmd_read);
        let mut binds = 0;
        let bytes = encoded::record(|e| {
            e.update_buffer(cmd, 0, bytemuck::cast_slice(&cmd_reset()));
            e.set_pipeline(p);
            for (b, n) in [(fall, count), (drip, drips)] {
                if n > 0 {
                    e.bind_set(0, b);
                    e.dispatch(groups(n, GROUP), 1, 1);
                    binds += 1;
                }
            }
            if sample {
                e.copy_buffer(CopyBufferCmd { src: cmd, dst: cmd_read, bytes: CMD_BYTES, ..CopyBufferCmd::default() });
            }
        });
        let Some(bytes) = bytes else {
            out.status = status::FAILED;
            return;
        };
        self.frames = frames;
        if sample {
            self.sample_gen = frames;
            self.sample_walked = count.max(0) as u32;
            out.sample = frames as i32;
        }
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
        out.binds = binds;
    }

    /// A sampled cull's commands landed (`words`, or `None` when its list did not run or the read failed): the
    /// period line's figure, and, the first time a command wanted more survivors than the records keep, the line
    /// saying the rest are not drawn. A generation not in flight is stale and ignored.
    pub fn sampled(&mut self, generation: i32, words: Option<&[u32; CMD_WORDS]>) {
        if generation <= 0 || generation as u32 != self.sample_gen {
            return;
        }
        self.sample_gen = 0;
        let Some(w) = words else { return };
        self.kept = w[1];
        self.walked = self.sample_walked;
        let want = wanted(w[8], w[9]);
        if cap_says(want, self.cap_logged) {
            self.cap_logged = true;
            global_always(&format!(
                "AlloyRenderer: the precipitation kept {REC_CAP} of {want} visible drops in one draw -- the rest are NOT \
                 drawn; lower weather.count or weather.density, or raise the record cap"
            ));
        }
    }

    /// The period line's cull figure: drops the fall kept, and the lattice points it walked (0: none to say).
    pub fn kept(&self) -> (u32, u32) {
        (self.kept, self.walked)
    }
}

/// The lifetime owner. Lock order: after [`crate::colour::COLOUR`], before [`crate::encoded`].
pub static WEATHER: SpinMutex<WeatherState> = SpinMutex::new(WeatherState::fresh(0));

#[cfg(test)]
mod tests;
