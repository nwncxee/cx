//! The C ABI of the passes' program slots (`cx_alloy::programs::slots`): loading one by pass and slot, an interface
//! program from a text the shim made, and the units and texts the shim's remaining builders and checks ask for.
//!
//! **Thread.** The loads are the game's thread's and refuse another; [`cxrs_prog_set_notice`]'s callback runs on it, inside
//! a load, and so does [`cxrs_prog_take`]'s. The rest run on any thread and reach no engine. No lock is held across a
//! callback.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use cx_alloy::programs::build::{NoticeFn, set_notice};
use cx_alloy::programs::slots::{self as loads, Form, TakeFn, set_taker};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::alloy::shader::slots::{self, Hosted, StageImage};
use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_vk::Device;
use cx_vk::error::Refusal;

use super::pass::{bytes_in, dev_in, out_ok};
use super::shader::{Text, give, text_in};
use crate::graphics::vk_glsl::{P16GlslBuf, pack_program, pack_units, unpack_units, vec_to_buf};

/// Uniform blocks that can be are laid out `scalar` (the shim's `VkGlsl.ScalarBlocks`).
pub const SCALAR_BLOCKS: u32 = 1;

const BAD: u32 = Refusal::BadArg.code() as u32;

fn device(flags: u32) -> DeviceOpts {
    DeviceOpts { scalar_blocks: flags & SCALAR_BLOCKS != 0 }
}

/// The post stack's hosted stage: its fragment text, and the images of the native stage it is built from, a line each: a
/// digit (1 it keeps last frame's half, 2 it is a volume), then its name.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostedIn {
    pub fs: Text,
    pub images: Text,
    /// It is built from a native stage at all.
    pub native: u8,
}

fn images(lines: &str) -> Vec<StageImage<'_>> {
    let one = |l| {
        let bits = str::as_bytes(l).first()?.wrapping_sub(b'0');
        Some(StageImage { name: l.get(1..)?, history: bits & 1 != 0, volume: bits & 2 != 0 })
    };
    lines.lines().filter_map(one).collect()
}

/// Runs `f` over the hosted stage at `p`; `None` for one that cannot be read. A null `p` is no hosted stage.
///
/// # Safety
/// `p` null or readable, its texts valid for their lengths.
unsafe fn with_hosted<T>(p: *const HostedIn, f: impl FnOnce(Option<Hosted>) -> T) -> Option<T> {
    if p.is_null() {
        return Some(f(None));
    }
    if !p.is_aligned() {
        return None;
    }
    let h = unsafe { *p };
    let fs = unsafe { text_in(h.fs.ptr, h.fs.len) }?;
    let list = images(unsafe { text_in(h.images.ptr, h.images.len) }?);
    Some(f(Some(Hosted { fs, images: (h.native != 0).then_some(&list[..]) })))
}

/// Loads slot `slot` of pass `pass` (`cx_alloy::PASS_*`) in form `variant` (`cx_alloy::programs::slots::Form`): the
/// overrides first, then the shipped text. `hosted` is the hosted stage's text, null for any other slot. `out` takes the
/// names each lost override is counted under, a line each, and for a hosted stage what the program that loaded declares,
/// packed as a translated program. 0, the pass's refusal code, or `NOTHING` when the slot has no text for this module.
/// The shim wakes the pipeline linker after. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `hosted` null or readable, its texts valid; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_load(
    dev: *const Device,
    pass: u8,
    slot: u32,
    variant: u32,
    hosted: *const HostedIn,
    flags: u32,
    out: *mut [P16GlslBuf; 2],
) -> u32 {
    if !out_ok(out) {
        return BAD;
    }
    unsafe { out.write(Default::default()) };
    let Some(form) = Form::of(variant) else { return BAD };
    let dev = unsafe { dev_in(dev) };
    let Some(done) = (unsafe { with_hosted(hosted, |h| loads::load(dev, pass, slot, form, h, device(flags))) }) else {
        return BAD;
    };
    let mut lost = String::new();
    for l in &done.lost {
        lost.push_str(l);
        lost.push('\n');
    }
    let declared = if hosted.is_null() {
        P16GlslBuf::default()
    } else {
        vec_to_buf(pack_program(&GlslProgramOut { opaques: done.declared.opaques, ..Default::default() }))
    };
    unsafe { out.write([vec_to_buf(lost.into_bytes()), declared]) };
    done.code
}

/// Loads interface program `id` from a text the shim made: `texts` are its label and its two stages, `units` (`units_len`
/// bytes, packed) the binding of every sampler without one. 0 or the refusal code. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `texts` readable and each valid for its length; `units` valid for its length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_load_interface(
    dev: *const Device,
    id: u32,
    texts: *const [Text; 3],
    units: *const u8,
    units_len: usize,
    flags: u32,
) -> u32 {
    if !out_ok(texts.cast_mut()) {
        return BAD;
    }
    let [Some(label), Some(vs), Some(fs)] = unsafe { *texts }.map(|t| unsafe { text_in(t.ptr, t.len) }) else { return BAD };
    let Some(units) = (unsafe { bytes_in(units, units_len) }) else { return BAD };
    let dev = unsafe { dev_in(dev) };
    loads::load_interface(dev, id, label, (vs, fs), &unpack_units(units), device(flags))
}

/// The shipped text of a slot as Vulkan GLSL into `*out`, packed as a translated program, or `hosted`'s in its place. 1; 0
/// with nothing written for a bad argument or a slot not loaded by [`cxrs_prog_load`]. **Thread:** any.
///
/// # Safety
/// `hosted` as in [`cxrs_prog_load`]; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_slot_text(
    pass: u8,
    slot: u32,
    hosted: *const HostedIn,
    flags: u32,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let text = unsafe { with_hosted(hosted, |h| loads::text(pass, slot, h, device(flags))) }.flatten();
    let Some(t) = text else { return 0 };
    unsafe { out.write(vec_to_buf(pack_program(&t))) };
    1
}

/// `texts` (a stage's text, then the images its native stage declares, as [`HostedIn::images`]) over binding table `units`
/// (packed), its storage images below `storage`: the table with the images in it into `*out`. 1; 0 with why not in `*out`,
/// which is empty for a bad argument. **Thread:** any.
///
/// # Safety
/// `texts` readable and each valid for its length; `units` valid for its length; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_stage_units(
    texts: *const [Text; 2],
    units: *const u8,
    units_len: usize,
    storage: u32,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) || !out_ok(texts.cast_mut()) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let [Some(text), Some(list)] = unsafe { *texts }.map(|t| unsafe { text_in(t.ptr, t.len) }) else { return 0 };
    let Some(units) = (unsafe { bytes_in(units, units_len) }) else { return 0 };
    let (ok, bytes) = match slots::stage_units(unpack_units(units), text, &images(list), storage) {
        Ok(u) => (1, pack_units(&u)),
        Err(why) => (0, why.into_bytes()),
    };
    unsafe { out.write(vec_to_buf(bytes)) };
    ok
}

/// Two samplers of the full-screen stage `src` that share a unit, said into `*out`. 1; 0 with nothing written when each has
/// its own. **Thread:** any.
///
/// # Safety
/// `src` valid for `len` bytes; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_shared_unit(src: *const u8, len: usize, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { give(text_in(src, len).and_then(slots::shared_unit), out) }
}

/// Interface pair `texts` with its fragment stage as a model view's front-distance (`front`) or accumulation pass, as
/// Vulkan GLSL packed into `*out`. 1; 0 with nothing written for a stage that has none. For the checks: a load makes its
/// own ([`cxrs_prog_load`]). **Thread:** game.
///
/// # Safety
/// `texts` readable and each valid for its length; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_weighted(texts: *const [Text; 2], front: u8, flags: u32, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) || !out_ok(texts.cast_mut()) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let [Some(vs), Some(fs)] = unsafe { *texts }.map(|t| unsafe { text_in(t.ptr, t.len) }) else { return 0 };
    let Some(fs) = loads::weighted_text(fs, front != 0) else { return 0 };
    unsafe { out.write(vec_to_buf(pack_program(&slots::plain(vs, &fs, &BTreeMap::new(), device(flags))))) };
    1
}

/// Registers what puts "compiling shaders" on screen: a load calls it ahead of a stage no cache holds. **Thread:** any,
/// before the first load; the callback runs on the game's.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_prog_set_notice(f: Option<NoticeFn>) {
    if let Some(f) = f {
        set_notice(f);
    }
}

/// Self-check seam: while `f` is set, every load hands its program to it and none reaches a device, so there need be no
/// device. Null takes it away. **Thread:** game.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_prog_take(f: Option<TakeFn>) {
    set_taker(f);
}

#[cfg(test)]
mod tests;
