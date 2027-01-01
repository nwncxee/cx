//! The near snow surface on Vulkan (`cx_snowsheet_c`): snow as geometry over the ground round the camera's focus. One compute
//! dispatch works out its vertices into an image that the surface's vertex stage reads; the draws, its depth and its shading,
//! are two plain batches of the world's passes ([`crate::world`]), so that lights, fog and the screen-space passes take it for
//! ground.
//!
//! The C# side (`managed/Alloy/AlloyRenderer.VkSnowSheet.cs`) asks [`cx_core::alloy::pass::snow_sheet`] whether and where the
//! frame draws it, makes the image, fills the stage's block and hands its bindings to [`SheetState::record`]. This file owns
//! the pipeline, the recording and the stand-down's line.

use cx_core::alloy::pass::light_grid::groups;
use cx_core::alloy::pass::snow_sheet::{GROUP, IMAGE_H, IMAGE_W};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{Access, ImageId};

use bytemuck::{Pod, Zeroable};

use crate::device::{PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// The one program slot.
pub const SLOT_VERTICES: u8 = 0;

/// What [`SheetState::record`] answers (C# mirror `RustAlloySheetOut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct SheetOut {
    pub status: u8,
    pub _pad: [u8; 3],
    /// [`status::RECORDED`]: the bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
}

/// The stage on one device.
pub struct SheetState {
    /// [`PassDevice::key`] of the device the pipeline lives on; 0 = none.
    key: usize,
    prog: Program,
    /// The surface was refused for good, and that was said: it is not drawn until a shader reload.
    failed: bool,
}

impl SheetState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, prog: Program::Wanted, failed: false }
    }

    /// A different device: the pipeline held belongs to the old one; start over without destroying it.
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

    /// No surface until a shader reload: its stage, its image or one of its draws was refused. Said once.
    pub fn stand_down(&mut self, dev: &impl PassDevice) {
        self.adopt(dev.key());
        self.prog.drop_on(dev);
        if !self.failed {
            self.failed = true;
            global_always(
                "AlloyRenderer: the near snow surface was REFUSED (logged above) -- snow close to the camera is drawn flat on \
                 the ground, as with the setting off, until the shaders are read again",
            );
        }
    }

    /// Loads the stage from the shim's SPIR-V. `last`: the shim has no other text to try, so a refusal is final and
    /// stands the surface down.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot != SLOT_VERTICES {
            return status::BAD_SLOT;
        }
        let code = crate::device::load_program(dev, &mut self.prog, ProgramKind::Compute, a, b, "vk near snow surface");
        if code != 0 {
            self.prog = Program::Wanted;
            if last {
                self.stand_down(dev);
            }
        }
        code
    }

    /// Drops the pipeline (a shader reload) and lifts a stand-down.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.prog.drop_on(dev);
        self.failed = false;
    }

    /// [`status::READY`] with the stage standing on `dev`, [`status::NEED_PROGRAMS`] when it is to load, or the stand-down.
    pub fn begin(&mut self, dev: &impl PassDevice) -> u8 {
        self.adopt(dev.key());
        match (self.failed, self.prog.id()) {
            (true, _) => status::FAILED,
            (_, Some(_)) => status::READY,
            _ => status::NEED_PROGRAMS,
        }
    }

    /// The vertices' dispatch over `set` into the shared encoder, then `image`, which it writes, handed over for reading.
    /// [`status::FAILED`] without the stage or the image, or with the encoder full: the frame then draws no surface.
    pub fn record(&mut self, set: &Bindings<'_>, image: ImageId, out: &mut SheetOut) {
        *out = SheetOut { status: status::FAILED, ..SheetOut::default() };
        let Some(pipe) = self.prog.id().filter(|_| !self.failed && !image.is_null()) else { return };
        let bytes = encoded::record(|e| {
            e.set_pipeline(pipe);
            e.bind_set(0, set);
            e.dispatch(groups(IMAGE_W, GROUP), groups(IMAGE_H, GROUP), 1);
            e.read_images(&[image], Access::SampledRead);
        });
        if let Some(bytes) = bytes {
            *out = SheetOut { status: status::RECORDED, bytes: bytes as i32, ..SheetOut::default() };
        }
    }
}

/// The lifetime owner. Lock order: before [`crate::encoded`].
pub static SNOW_SHEET: SpinMutex<SheetState> = SpinMutex::new(SheetState::fresh(0));

#[cfg(test)]
mod tests;
