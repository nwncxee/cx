//! The colour machinery's C ABI (`cx_alloy::colour`), for the shim's `AlloyRenderer.VkRustProg` and `VkProgFree`:
//! register a built program with its bind plan, and remove it.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::colour::declared::Reads;
use cx_alloy::colour::plan::{SetScratch, class, own_sampled, resolve};
use cx_alloy::colour::program::{Waits, register};
use cx_alloy::colour::{COLOUR, FrameBinds, Names, Own, PlanEntry};
use cx_alloy::frame::arena::ArenaHead;
use cx_alloy::programs::source::on_game_thread;
use cx_vk::Device;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::ImageBinding;

use super::frame_dispatch::put_set;
use super::pass::{dev_in, slice_in};
use super::pass_fog::{FogBindSet, set_in};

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

/// Which draws have a missing pipeline built on the spot from here on: a `cx_alloy::colour::program::Waits`. The frame says so
/// for its own length; a check, which wants every draw, finds `All`.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_colour_waits(which: u8) {
    COLOUR.lock().set_waits(Waits::of(which));
}

/// The programs of the table, by the bit of their number, a pipeline of which turned out refused for good as it was drawn with,
/// since the last call: the pass that took it as on its way is to ask for its programs again
/// (`cx_alloy::colour::program::ColourState::take_unheard`).
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_unheard(dev: *const Device) -> u64 {
    unsafe { dev_in(dev) }.map_or(0, |d| COLOUR.lock().take_unheard(d))
}

/// Has the workers build program `new` the pipelines of `old`, whose place it is to take
/// (`cx_alloy::colour::program::ColourState::follow`). 1 while one is still to come.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_follow(dev: *const Device, old: u64, new: u64) -> u8 {
    u8::from(unsafe { dev_in(dev) }.is_some_and(|d| COLOUR.lock().follow(d, old, new)))
}

/// 1 when a draw asked for program `h` since the last call (`cx_alloy::colour::program::ColourState::take_drawn`).
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_drawn(dev: *const Device, h: u64) -> u8 {
    u8::from(unsafe { dev_in(dev) }.is_some_and(|d| COLOUR.lock().take_drawn(d, h)))
}

/// The sampled bindings of a draw that are its own (`cx_alloy::colour::plan::own_sampled`, which every record resolves
/// by), in the plan's order: `own` by slot, then the textures it names in `units`. How many were written to `out`, which
/// holds `cap`. For the self-checks, whose device records nothing.
///
/// # Safety
/// `plan`, `units` and `own` are null or valid for their counts, and `out` for `cap` writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_own(
    plan: *const PlanEntry,
    n_plan: usize,
    units: *const i32,
    n_units: usize,
    own: *const ImageBinding,
    n_own: usize,
    out: *mut ImageBinding,
    cap: usize,
) -> usize {
    if !on_game_thread() {
        return 0;
    }
    let (plan, units, sampled) = unsafe {
        (slice_in(plan, n_plan).unwrap_or(&[]), slice_in(units, n_units).unwrap_or(&[]), slice_in(own, n_own).unwrap_or(&[]))
    };
    let own = Own { sampled, names: Some(Names { units, frame: 0 }), ..Own::default() };
    let mut n = 0;
    for b in plan.iter().filter(|e| e.class == class::SAMPLED).filter_map(|e| own_sampled(e, &own)) {
        if n >= cap || out.is_null() {
            break;
        }
        unsafe { out.add(n).write(b) };
        n += 1;
    }
    n
}

/// The set of a draw that binds `own` over the frame's `binds` (`cx_alloy::colour::plan::resolve`, which every record resolves
/// by), with no loose block, into `*set`'s arrays. 1 when it resolved. For the self-checks, whose device records nothing.
///
/// # Safety
/// `plan` null or valid for its count, `own` null or as [`set_in`], `binds` null or readable, `set` as [`put_set`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_colour_set(
    plan: *const PlanEntry,
    n_plan: usize,
    own: *const FogBindSet,
    binds: *const FrameBinds,
    set: *mut FogBindSet,
) -> u8 {
    if !on_game_thread() {
        return 0;
    }
    let (Some(plan), Some(own)) = (unsafe { slice_in(plan, n_plan) }, unsafe { set_in(own) }) else { return 0 };
    let Some(binds) = (unsafe { slice_in(binds, 1) }).and_then(|b| b.first()) else { return 0 };
    let mut scratch = SetScratch::default();
    let ok = resolve(plan, binds, None, &own_of(&own), &mut scratch).is_ok();
    u8::from(ok && unsafe { put_set(&scratch, set) }.is_some())
}

/// A set's bindings as a draw's own, by slot.
pub(super) fn own_of<'a>(b: &Bindings<'a>) -> Own<'a> {
    Own { sampled: b.sampled, images: b.storage_images, storage: b.storage, uniforms: b.uniforms, names: None }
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
        assert_eq!(unsafe { cxrs_alloy_colour_follow(core::ptr::null(), 1, 2) }, 0);
        assert_eq!(unsafe { cxrs_alloy_colour_drawn(core::ptr::null(), 1) }, 0);
    }

    #[test]
    fn a_draws_own_bindings_stop_at_the_room_given() {
        let entry = |binding, class| PlanEntry { binding, class, kind: 34, ..PlanEntry::default() };
        let plan = [entry(3, class::UBO), entry(3, class::SAMPLED), entry(4, class::SAMPLED), entry(5, class::SAMPLED)];
        let own = [5, 3].map(|slot| ImageBinding { slot, image: cx_vk::types::ImageId(slot), ..ImageBinding::default() });
        let mut out = [ImageBinding::default(); 2];
        let mut run = |cap, plan: *const PlanEntry| unsafe {
            cxrs_alloy_colour_own(plan, 4, core::ptr::null(), 0, own.as_ptr(), 2, out.as_mut_ptr(), cap)
        };
        assert_eq!((run(1, plan.as_ptr()), run(0, plan.as_ptr()), run(2, core::ptr::null())), (1, 0, 0));
        assert_eq!(run(2, plan.as_ptr()), 2);
        assert_eq!(out, [own[1], own[0]], "in the plan's order");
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
