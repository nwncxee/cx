//! The HDR colour-space bracket on Vulkan (C# `AlloyRenderer.VkPasses` `VkHdrSpace*`): `cx_hdrspace_cs` converts
//! the scene HDR target in place between linear and display-encoded values, around the hosted blended range and
//! ahead of the OIT resolve that composites in display space.
//!
//! This pass owns the program (the shim compiles the text at the group side [`HdrSpaceState::arm`] answers) and
//! records the dispatch; the shim places it in its list. What the group side is is
//! `cx_core::alloy::pass::hdr_space`'s.

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::hdr_space::{group_for, push_word};
pub use cx_core::alloy::pass::hdr_space::SLOT_SPACE;
use cx_core::alloy::pass::light_grid::groups;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{ImageBinding, ImageId, SamplerId};

use crate::device::{PassDevice, Program, ProgramKind};
use crate::{encoded, status};

/// What an arm or a record answers (C# mirror `RustAlloyHdrSpaceOut`, 12 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct HdrSpaceOut {
    /// [`crate::status`]
    pub status: u8,
    pub _pad: [u8; 3],
    /// The group side the text is compiled at (its `CX_HDRSPACE_GROUP`).
    pub group: i32,
    /// The bytes pending for the shim's `CommandList.AppendRust` after a record.
    pub bytes: i32,
}

/// The lifetime owner's state: the program on one device and the side it was built at.
pub struct HdrSpaceState {
    key: usize,
    prog: Program,
    group: i32,
    said: bool,
}

impl HdrSpaceState {
    pub const fn fresh(key: usize) -> Self {
        Self { key, prog: Program::Wanted, group: 0, said: false }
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

    /// Loads [`SLOT_SPACE`] from the shim's SPIR-V (empty: its text did not compile): 0 or the refusal code. A
    /// refusal on the last try stands the bracket down for the session, said once.
    pub fn load_program(&mut self, dev: &impl PassDevice, slot: u8, a: &[u8], b: &[u8], last: bool) -> u8 {
        self.adopt(dev.key());
        if slot != SLOT_SPACE {
            return status::BAD_SLOT;
        }
        let code = crate::device::load_program(dev, &mut self.prog, ProgramKind::Compute, a, b, "vk hdr space bracket");
        if code != 0 && !last {
            self.prog = Program::Wanted;
        }
        if code != 0 && last && !self.said {
            self.said = true;
            global_always(
                "AlloyRenderer: the Vulkan HDR colour-space bracket was REFUSED (logged above) -- hosted blended passes blend linearly this session",
            );
        }
        code
    }

    /// A shader reload: the program is built again on the next arm, and a refusal is said again.
    pub fn drop_programs(&mut self, dev: &impl PassDevice) {
        if self.key != dev.key() {
            return;
        }
        self.prog.drop_on(dev);
        self.said = false;
    }

    /// Is the bracket there this frame: READY; NEED_PROGRAMS with the side to compile the text at in `out.group`;
    /// FAILED (refused for the session).
    pub fn arm(&mut self, dev: &impl PassDevice, max_invocations: u32, out: &mut HdrSpaceOut) {
        self.adopt(dev.key());
        if self.prog == Program::Wanted {
            self.group = group_for(max_invocations);
        }
        let s = match self.prog {
            Program::Wanted => status::NEED_PROGRAMS,
            Program::Refused => status::FAILED,
            Program::Ready(_) => status::READY,
        };
        *out = HdrSpaceOut { status: s, group: self.group, ..HdrSpaceOut::default() };
    }

    /// Records `hdr` (`w` x `h`) converted in place, to display space or back: RECORDED with the byte count;
    /// FAILED when the bracket is not ready on this device, the target is none, or the recording was refused.
    pub fn record(&self, dev: &impl PassDevice, hdr: ImageId, w: i32, h: i32, to_display: bool, out: &mut HdrSpaceOut) {
        *out = HdrSpaceOut { status: status::FAILED, group: self.group, ..HdrSpaceOut::default() };
        let Some(pipe) = self.prog.id().filter(|_| self.key == dev.key()) else { return };
        if hdr.is_null() || w <= 0 || h <= 0 {
            return;
        }
        let g = self.group;
        let store = [ImageBinding { slot: 0, image: hdr, sampler: SamplerId::NULL, mip: 0 }];
        let word = push_word(to_display);
        let made = encoded::record(|e| {
            e.set_pipeline(pipe);
            e.bind_set(0, &Bindings { storage_images: &store, ..Bindings::default() });
            e.push_constants(0, bytemuck::bytes_of(&word));
            e.dispatch(groups(w, g), groups(h, g), 1);
        });
        if let Some(n) = made {
            out.status = status::RECORDED;
            out.bytes = n as i32;
        }
    }
}

/// The lifetime owner: one bracket per process, keyed by device.
pub static HDR_SPACE: SpinMutex<HdrSpaceState> = SpinMutex::new(HdrSpaceState::fresh(0));

#[cfg(test)]
mod tests;
