//! The C ABI of a native stage's sets (`cx_alloy::programs::stage_set`): its passes, or the program of its sky, are asked for
//! as one ([`cxrs_prog_set_passes`], [`cxrs_prog_set_sky`]), polled until all of it is made and then taken.
//!
//! **Thread:** the game's, every call.

use alloc::vec::Vec;

use cx_alloy::programs::build::Quiet;
use cx_alloy::programs::graphics::Got;
use cx_alloy::programs::stage_set::{self, By, Made, Polled};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_vk::Device;

use super::content_pairs::{POLL_LATER, POLL_READY, POLL_REFUSED, POLL_UNASKED, POLL_WAITING, PairNames, SkyOut, names};
use super::content_stage::push_params;
use super::pass::{dev_in, out_ok};
use super::program_slots::{SCALAR_BLOCKS, StagePassOut, made_out};
use super::shader::{Text, text_in};
use crate::graphics::vk_glsl::vec_to_buf;

const fn by(flags: u32, cpus: u32) -> By {
    By { device: DeviceOpts { scalar_blocks: flags & SCALAR_BLOCKS != 0 }, cpus: cpus as usize, with: &Quiet }
}

/// Asks for the passes of a stage that declares `images` ([`super::program_slots::HostedIn::images`]): `passes` is a line
/// each, the pass's file, a space and its name in the log. `flags` as a load of one takes them, `cpus` the machine's. The set, the
/// caller's to drop ([`cxrs_prog_set_drop`]); 0 for a bad argument. **Thread:** game.
///
/// # Safety
/// Both texts valid for their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_set_passes(passes: Text, images: Text, flags: u32, cpus: u32) -> u64 {
    let [Some(passes), Some(images)] = [passes, images].map(|t| unsafe { text_in(t.ptr, t.len) }) else { return 0 };
    stage_set::passes(passes.lines().filter_map(|l| l.split_once(' ')), images, by(flags, cpus))
}

/// Asks for the program of sky pair `args`, as [`cxrs_prog_set_passes`] does for a stage's passes. **Thread:** game.
///
/// # Safety
/// `args` readable, its texts and `images` valid for their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_set_sky(args: *const PairNames, images: Text, flags: u32, cpus: u32) -> u64 {
    let (Some((n, ..)), Some(images)) = (unsafe { (names(args), text_in(images.ptr, images.len)) }) else { return 0 };
    stage_set::sky(n, images, by(flags, cpus))
}

/// Takes `set` as far on as it goes now, reading one text or, `all`, every one: `POLL_*` of [`super::content_pairs`], where
/// unasked is a set that went with its device. A refusal has been said. The shim wakes the pipeline workers after. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_set_poll(dev: *const Device, set: u64, all: u8) -> u32 {
    let Some(dev) = (unsafe { dev_in(dev) }) else { return POLL_UNASKED };
    match stage_set::poll(dev, set, all != 0) {
        Polled::Unasked => POLL_UNASKED,
        Polled::Waiting => POLL_WAITING,
        Polled::Later => POLL_LATER,
        Polled::Ready => POLL_READY,
        Polled::Refused => POLL_REFUSED,
    }
}

/// Takes pass `at` of `set` into `*out`, as `cxrs_prog_load_stage_pass` gives one. 1; 0 with nothing in it for a pass that is
/// not made or was taken. **Thread:** game.
///
/// # Safety
/// `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_set_take_pass(set: u64, at: u32, out: *mut StagePassOut) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(StagePassOut::default()) };
    let Some(Made::Pass(m)) = stage_set::take(set, at as usize) else { return 0 };
    unsafe { out.write(StagePassOut { made: made_out(m.declares, &m.layout, m.pipe), group: m.group }) };
    1
}

/// Takes the program of the sky `set` is of into `*out`, as `cxrs_prog_sky` gives one; 1 and 0 as
/// [`cxrs_prog_set_take_pass`]. **Thread:** game.
///
/// # Safety
/// `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_set_take_sky(set: u64, out: *mut SkyOut) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(SkyOut::default()) };
    let Some(Made::Sky(handle, params)) = stage_set::take(set, 0) else { return 0 };
    let mut packed = Vec::new();
    push_params(&mut packed, &params);
    let got = Got { handle, made: true, ..Got::default() };
    unsafe { out.write(SkyOut { got: got.into(), params: vec_to_buf(packed) }) };
    1
}

/// Drops `set` with what was made of it and not taken. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_set_drop(dev: *const Device, set: u64) {
    if let Some(dev) = unsafe { dev_in(dev) } {
        stage_set::release(dev, set);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Text = Text { ptr: core::ptr::null(), len: 0 };
    const BAD: Text = Text { ptr: core::ptr::null(), len: 1 };

    #[test]
    fn bad_arguments_are_refused() {
        let dev = core::ptr::null();
        let (mut pass, mut sky) = (StagePassOut::default(), SkyOut::default());
        unsafe {
            assert_eq!((cxrs_prog_set_passes(BAD, NONE, 0, 1), cxrs_prog_set_passes(NONE, BAD, 0, 1)), (0, 0));
            assert_eq!(cxrs_prog_set_sky(core::ptr::null(), NONE, 0, 1), 0);
            assert_eq!(cxrs_prog_set_poll(dev, 1, 0), POLL_UNASKED);
            assert_eq!((cxrs_prog_set_take_pass(0, 0, &mut pass), cxrs_prog_set_take_sky(0, &mut sky)), (0, 0));
            assert_eq!(cxrs_prog_set_take_pass(0, 0, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_prog_set_take_sky(0, core::ptr::null_mut()), 0);
            cxrs_prog_set_drop(dev, 1);
        }
        assert!(pass.made.pipe == 0 && sky.got.handle == 0);
    }
}
