//! The weather's surface maps on Vulkan (`cx_wx_*_c`): the cover layer copied out of the sun array, the snow
//! field's downsample and two blurs, the wetness map's integrate and scatter, the shelter cache, and the noise,
//! ripple and lump tiles -- each one compute dispatch writing one map that every later pass samples.
//!
//! The C# side (`managed/Alloy/AlloyRenderer.VkWxSurface.cs`) compiles the eight stages and hands their SPIR-V to
//! [`SurfaceState::load_program`], keeps their reflection, makes the maps and samplers, decides with `Weather` which
//! maps this frame writes, writes each dispatch's loose block and fills its bindings, then hands the frame's copy and
//! dispatches to [`SurfaceState::record`] in one call. This file owns the pipelines, the recording, the ripple tile's
//! pacing and the stand-down's line; the decisions are `cx_core::alloy::pass::wx_surface`'s.

use cx_core::alloy::pass::light_grid::groups;
use cx_core::alloy::pass::wx_surface::{GROUP, MAX_STEPS, SLOTS, need_mask, ripple_pace};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{Access, CopyImageCmd, ImageId};

use bytemuck::{Pod, Zeroable};

use crate::device::{PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// The program slots, the bits of [`SurfaceBegin::need`] and the `slot` of `cxrs_prog_load`.
pub const SLOT_SCATTER: u8 = 0;
pub const SLOT_INTEGRATE: u8 = 1;
pub const SLOT_SHELTER: u8 = 2;
pub const SLOT_NOISE: u8 = 3;
pub const SLOT_RIPPLE: u8 = 4;
pub const SLOT_SNOW_DOWN: u8 = 5;
pub const SLOT_SNOW_BLUR: u8 = 6;
pub const SLOT_CLUMP: u8 = 7;

const LABELS: [&str; SLOTS as usize] = [
    "vk weather map scatter",
    "vk weather map integrate",
    "vk weather shelter cache",
    "vk weather noise tile",
    "vk weather ripple tile",
    "vk weather snow downsample",
    "vk weather snow blur",
    "vk weather lump tile",
];

/// What [`SurfaceState::begin`] answers (C# mirror `RustAlloyWxSurfaceBegin`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SurfaceBegin {
    /// [`status::READY`]: every stage stands; [`status::NEED_PROGRAMS`]: load the slots in `need`;
    /// [`status::FAILED`]: a stage was refused, nothing is written until a shader reload.
    pub status: u8,
    pub need: u8,
    pub _pad: [u8; 2],
}

/// What [`SurfaceState::record`] answers (C# mirror `RustAlloyWxSurfaceOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SurfaceOut {
    pub status: u8,
    pub _pad: [u8; 3],
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
    /// Descriptor sets bound, for the shim's per-frame bind tally.
    pub binds: i32,
}

/// One dispatch: `slot`'s stage over the bindings the shim filled, covering `w` x `h` texels of `target` (its
/// storage image), which every later read then samples.
#[derive(Clone, Copy, Debug)]
pub struct Step<'a> {
    pub set: Bindings<'a>,
    pub slot: u8,
    pub w: i32,
    pub h: i32,
    pub target: ImageId,
}

impl Step<'_> {
    pub const EMPTY: Step<'static> = Step {
        set: Bindings { uniforms: &[], storage: &[], sampled: &[], storage_images: &[] },
        slot: 0,
        w: 0,
        h: 0,
        target: ImageId::NULL,
    };
}

/// The stages on one device, and the ripple tile's clock.
pub struct SurfaceState {
    /// [`PassDevice::key`] of the device the pipelines live on; 0 = none.
    key: usize,
    progs: [Program; SLOTS as usize],
    /// A stage was refused for good: no surface map is written until a shader reload.
    failed: bool,
    /// A ripple tile stands, the timestamp of the last frame that asked, and the seconds gathered since the tile.
    rip_valid: bool,
    rip_last: i64,
    rip_accum: f32,
}

impl SurfaceState {
    pub const fn fresh(key: usize) -> Self {
        Self {
            key,
            progs: [Program::Wanted; SLOTS as usize],
            failed: false,
            rip_valid: false,
            rip_last: 0,
            rip_accum: 0.0,
        }
    }

    /// A different device: the pipelines held belong to the old one; start over without destroying them.
    fn adopt(&mut self, key: usize) {
        if self.key != key {
            *self = Self::fresh(key);
        }
    }

    /// The device was destroyed: nothing held is valid, and a later device may reuse its address.
    pub fn forget(&mut self, key: usize) {
        if self.key == key {
            self.adopt(0);
        }
    }

    fn stand_down(&mut self, dev: &impl PassDevice) {
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        if !self.failed {
            self.failed = true;
            global_always(
                "AlloyRenderer: a Vulkan weather surface stage was REFUSED (logged above) -- no snow field, wetness map, \
                 shelter cache or ripples on Vulkan this session; the lit stage keeps its per-fragment fallbacks",
            );
        }
    }

    /// Loads `slot`'s stage from the shim's SPIR-V. `last`: the shim has no other text to try, so a refusal is final
    /// and stands every stage down.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot >= SLOTS {
            return status::BAD_SLOT;
        }
        let i = slot as usize;
        let code = crate::device::load_program(dev, &mut self.progs[i], ProgramKind::Compute, a, b, LABELS[i]);
        if code == 0 {
            return 0;
        }
        if !last {
            self.progs[i] = Program::Wanted;
            return code;
        }
        self.stand_down(dev);
        code
    }

    /// Drops the pipelines (a shader reload) and lifts a stand-down.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        for p in &mut self.progs {
            p.drop_on(dev);
        }
        self.failed = false;
    }

    /// Whether every stage stands on `dev`, which to load, or the stand-down.
    pub fn begin(&mut self, dev: &impl PassDevice, out: &mut SurfaceBegin) {
        *out = SurfaceBegin::default();
        self.adopt(dev.key());
        if self.failed {
            out.status = status::FAILED;
            return;
        }
        let ready = core::array::from_fn(|i| self.progs[i].id().is_some());
        out.need = need_mask(ready);
        out.status = if out.need == 0 { status::READY } else { status::NEED_PROGRAMS };
    }

    /// Whether this frame writes the ripple tile, at timestamp `now` of a `freq`-tick clock.
    pub fn ripple_due(&mut self, now: i64, freq: i64) -> bool {
        let p = ripple_pace(self.rip_valid, self.rip_last, now, freq, self.rip_accum);
        (self.rip_last, self.rip_accum) = (p.last, p.accum);
        p.due
    }

    /// The ripple tile holds nothing (no rain, a new or moved tile): the next ask writes it.
    pub fn ripple_reset(&mut self) {
        (self.rip_valid, self.rip_last, self.rip_accum) = (false, 0, 0.0);
    }

    /// The frame's surface work into the shared encoder: `copy` (the cover layer, then read by the stages) and the
    /// `steps` in order, each binding its stage (once for a run of one stage), its set, its dispatch over the
    /// texels it covers, then its target handed over for reading. [`status::IDLE`] with nothing to record;
    /// [`status::FAILED`] for more than [`MAX_STEPS`], a bad slot or a stage not loaded (nothing recorded), or a
    /// full encoder -- the ripple tile is then owed again.
    pub fn record(&mut self, copy: Option<&CopyImageCmd>, steps: &[Step<'_>], out: &mut SurfaceOut) {
        *out = SurfaceOut::default();
        if copy.is_none() && steps.is_empty() {
            out.status = status::IDLE;
            return;
        }
        let fits = steps.len() <= MAX_STEPS as usize;
        if self.failed || !fits || steps.iter().any(|s| self.pipe(s.slot).is_none()) {
            out.status = status::FAILED;
            return;
        }
        let progs = &self.progs;
        let bytes = encoded::record(|e| {
            if let Some(c) = copy {
                e.copy_image(*c);
                e.read_images(&[c.src, c.dst], Access::SampledRead);
            }
            let mut bound = None;
            for s in steps {
                let Some(p) = progs[s.slot as usize].id() else { continue };
                if bound != Some(p) {
                    e.set_pipeline(p);
                    bound = Some(p);
                }
                e.bind_set(0, &s.set);
                e.dispatch(groups(s.w, GROUP), groups(s.h, GROUP), 1);
                e.read_images(&[s.target], Access::SampledRead);
            }
        });
        let Some(bytes) = bytes else {
            self.ripple_reset();
            out.status = status::FAILED;
            return;
        };
        if steps.iter().any(|s| s.slot == SLOT_RIPPLE) {
            self.rip_valid = true;
        }
        out.status = status::RECORDED;
        out.bytes = bytes as i32;
        out.binds = steps.len() as i32;
    }

    fn pipe(&self, slot: u8) -> Option<cx_vk::types::PipelineId> {
        self.progs.get(slot as usize).and_then(|p| p.id())
    }
}

/// The lifetime owner. Lock order: before [`crate::encoded`].
pub static WX_SURFACE: SpinMutex<SurfaceState> = SpinMutex::new(SurfaceState::fresh(0));

#[cfg(test)]
mod tests;
