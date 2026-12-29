//! The C ABI of the warm-up (`cx_alloy::programs::warm`): the renderer's programs compiled ahead of the frame that draws them,
//! and the same threads over a batch of the shim's own texts.
//!
//! **Thread:** the game's, both; the threads they start take no callback into the shim.

use alloc::vec::Vec;

use cx_alloy::programs::warm::{self, Caps};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_vk::Device;
use cx_vk::types::{ShaderKind, StageSource};

use super::pass::{dev_in, slice_in};
use super::program::GET_SCALAR_BLOCKS;
use super::shader::text_in;

/// A flag of [`cxrs_prog_warm`]: the shipped texts go to a thread and the call returns; without it, every program is compiled
/// as the resource chain has it by the time it does.
pub const WARM_EARLY: u32 = 2;
/// The bloom's levels are packed.
pub const WARM_BLOOM_PACKED: u32 = 4;
/// A flag of [`cxrs_prog_warm`]: the world's programs alone, by a thread, as the resource chain has them now; the call returns.
pub const WARM_WORLD: u32 = 8;

/// Warms up `dev`'s programs as `flags` say (`WARM_*`, [`GET_SCALAR_BLOCKS`]) on a machine of `cpus`; nothing for a null
/// device, and off its thread.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_warm(dev: *const Device, cpus: u32, flags: u32) {
    let Some(dev) = (unsafe { dev_in(dev) }) else { return };
    let device = DeviceOpts { scalar_blocks: flags & GET_SCALAR_BLOCKS != 0 };
    let caps = Caps::of(dev, flags & WARM_BLOOM_PACKED != 0, device);
    if flags & WARM_WORLD != 0 {
        warm::world(dev, device, cpus as usize);
    } else if flags & WARM_EARLY != 0 {
        warm::early(dev, caps, cpus as usize);
    } else {
        warm::now(dev, caps, cpus as usize);
    }
}

/// 1 while the thread is still at what [`WARM_WORLD`] asked for. Game thread.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_prog_warming() -> u8 {
    u8::from(warm::world_runs())
}

/// Compiles the `n` stages at `stages` that no cache holds, on a machine of `cpus`, into the resident cache, the shim's
/// notice up first when there is one. A stage with a bad pointer, invalid UTF-8 or an unknown kind is passed over.
///
/// # Safety
/// `stages` readable for `n`, its texts valid for their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_precompile(stages: *const StageSource, n: usize, cpus: u32) {
    let Some(stages) = (unsafe { slice_in(stages, n) }) else { return };
    let batch: Vec<_> = stages
        .iter()
        .filter_map(|s| unsafe {
            Some((text_in(s.source, s.source_len)?, text_in(s.name, s.name_len)?, ShaderKind::from_u8(s.kind)?))
        })
        .collect();
    warm::batch(&batch, cpus as usize);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_arguments_are_nothing() {
        let bad = |source, source_len, kind| StageSource {
            source,
            source_len,
            name: core::ptr::null(),
            name_len: 0,
            kind,
            _pad: [0; 7],
        };
        let not_utf8 = [0xffu8];
        unsafe {
            for flags in [0, WARM_EARLY, WARM_WORLD] {
                cxrs_prog_warm(core::ptr::null(), 4, flags);
            }
            cxrs_prog_precompile(core::ptr::null(), 0, 4);
            cxrs_prog_precompile(core::ptr::null(), 3, 4);
            let all = [bad(core::ptr::null(), 1, 0), bad(not_utf8.as_ptr(), 1, 0), bad(core::ptr::null(), 0, 200)];
            cxrs_prog_precompile(all.as_ptr(), all.len(), 0);
        }
    }
}
