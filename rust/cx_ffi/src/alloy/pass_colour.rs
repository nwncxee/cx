//! The colour machinery's C ABI (`cx_alloy::colour`), for the shim's `AlloyRenderer.VkRustProg` and `VkProgFree`:
//! register a built program with its bind plan, and remove it.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::colour::{COLOUR, FrameBinds, PlanEntry};
use cx_alloy::colour::declared::Reads;
use cx_alloy::colour::program::register;
use cx_alloy::frame::arena::ArenaHead;
use cx_alloy::programs::source::on_game_thread;
use cx_vk::Device;

use super::pass::dev_in;

/// Registers program `handle` of the table (`cxrs_prog_get`, a content pair's) with the plan of its declarations
/// (`cx_alloy::colour::program::register`). Its handle here, or 0 when refused: not held on `dev`, or no vertex stage.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_prog_add(dev: *const Device, handle: u64) -> u64 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if on_game_thread() { register(d, handle) } else { 0 }
}

/// Removes program `h`, destroying its pipelines. 1 when it was registered on `dev`.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_prog_remove(dev: *const Device, h: u64) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    u8::from(COLOUR.lock().remove(d, h))
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `PlanEntry`, 1 `FrameBinds`, 2 `ArenaHead`,
/// 3 `Reads`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_colour_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<PlanEntry>(),
        1 => size_of::<FrameBinds>(),
        2 => size_of::<ArenaHead>(),
        3 => size_of::<Reads>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        assert_eq!(unsafe { cxrs_alloy_colour_prog_add(core::ptr::null(), 1) }, 0);
        assert_eq!(unsafe { cxrs_alloy_colour_prog_remove(core::ptr::null(), 1) }, 0);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!(cxrs_alloy_colour_abi_size(0), 12);
        assert_eq!(cxrs_alloy_colour_abi_size(1), 1192);
        assert_eq!(cxrs_alloy_colour_abi_size(2), 56);
        assert_eq!(cxrs_alloy_colour_abi_size(3), 24);
        assert_eq!(cxrs_alloy_colour_abi_size(4), 0);
    }
}
