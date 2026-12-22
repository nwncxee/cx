//! The C ABI of the passes' program slots (`cx_alloy::programs::slots`): loading one by pass and slot, an interface
//! program from a text the shim made, and the units and texts the shim's remaining builders and checks ask for.
//!
//! **Thread.** The loads are the game's thread's and refuse another; [`cxrs_prog_set_notice`]'s callback runs on it, inside
//! a load, and so does [`cxrs_prog_take`]'s. The rest run on any thread and reach no engine. No lock is held across a
//! callback.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use cx_alloy::PASS_GUI;
use cx_alloy::programs::build::{NoticeFn, Shaderc, set_notice};
use cx_alloy::programs::dispatch;
use cx_alloy::programs::slots::{self as loads, Form, TakeFn, set_taker};
use cx_alloy::programs::stage_pass::{self, Pass};
use cx_core::alloy::shader::authored;
use cx_core::alloy::shader::dispatch::{At, From};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::alloy::shader::slots::{self, Hosted, StageImage};
use cx_core::graphics::vk::glsl::{GlslProgramOut, glsl_translate_compute};
use cx_vk::Device;
use cx_vk::error::Refusal;
use cx_vk::types::PipelineId;

use super::pass::{bytes_in, dev_in, out_ok};
use super::shader::{Text, give, text_in};
use crate::graphics::vk_glsl::{P16GlslBuf, pack_program, pack_units, unpack_units, vec_to_buf};

/// Uniform blocks that can be are laid out `scalar` (the shim's `VkGlsl.ScalarBlocks`).
pub const SCALAR_BLOCKS: u32 = 1;
/// [`cxrs_prog_slot_text`]: over the resource chain.
pub const TEXT_LIVE: u32 = 2;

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

/// How a load went, for [`cxrs_prog_load`]; the buffers are the caller's to free.
#[repr(C)]
#[derive(Default)]
pub struct ProgOut {
    /// The names each lost override is counted under, a line each.
    pub lost: P16GlslBuf,
    /// What the program that loaded declares, packed as a translated program: a hosted stage's or a dispatch's.
    pub declared: P16GlslBuf,
    /// A dispatch's loose block: its bytes, then each loose uniform's offset and size, as `i32`s; empty for none.
    pub layout: P16GlslBuf,
    /// The pipeline the caller now owns, under a form that asks for one.
    pub pipe: u32,
    /// The dispatch is an override's or an author's module.
    pub external: u8,
}

fn slot_out(d: loads::Loaded, hosted: bool) -> (u32, ProgOut) {
    let declares = GlslProgramOut { opaques: d.declared.opaques, ..Default::default() };
    let declared = if hosted { vec_to_buf(pack_program(&declares)) } else { P16GlslBuf::default() };
    let lost = d.lost.iter().flat_map(|l| [l.as_str(), "\n"]).collect::<String>();
    (d.code, ProgOut { lost: vec_to_buf(lost.into_bytes()), declared, ..ProgOut::default() })
}

/// A loose block as [`ProgOut::layout`] has one.
pub(super) fn layout_buf(l: &dispatch::Layout) -> P16GlslBuf {
    if l.bytes == 0 {
        return P16GlslBuf::default();
    }
    let words = l.members.iter().flat_map(|m| [m.offset, m.size]);
    vec_to_buf(core::iter::once(l.bytes).chain(words).flat_map(i32::to_le_bytes).collect())
}

/// What the shim fills and binds of a dispatch, and the pipeline it owns.
fn made_out(declares: GlslProgramOut, l: &dispatch::Layout, pipe: PipelineId) -> ProgOut {
    let declares = GlslProgramOut { loose: declares.loose, opaques: declares.opaques, ..Default::default() };
    ProgOut {
        declared: vec_to_buf(pack_program(&declares)),
        layout: layout_buf(l),
        pipe: pipe.0,
        ..ProgOut::default()
    }
}

fn dispatch_out(d: dispatch::Loaded, label: &str) -> (u32, ProgOut) {
    let lost = vec_to_buf([label, "\n"].concat().repeat(d.lost as usize).into_bytes());
    let out = made_out(d.declares, &d.layout, d.pipe);
    (d.code, ProgOut { lost, external: u8::from(d.external), ..out })
}

/// Loads slot `slot` of pass `pass` (`cx_alloy::PASS_*`) in form `variant` (`cx_alloy::programs::slots::Form`): the
/// overrides first, then the shipped text. `hosted` is the hosted stage's text, null for any other slot. `out` takes how
/// it went. 0, the pass's refusal code, or `NOTHING` when the slot has no text for this module. The shim wakes the
/// pipeline linker after. **Thread:** game.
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
    out: *mut ProgOut,
) -> u32 {
    if !out_ok(out) {
        return BAD;
    }
    unsafe { out.write(ProgOut::default()) };
    let Some(form) = Form::of(variant) else { return BAD };
    let (dev, opts) = (unsafe { dev_in(dev) }, device(flags));
    let (code, went) = match (form, dispatch::find(pass, slot)) {
        (Form::Plain(at) | Form::Owned(at), Some(d)) if hosted.is_null() => {
            let owned = matches!(form, Form::Owned(_));
            dispatch_out(dispatch::load(dev, (pass, slot), at, owned, opts, &Shaderc), d.label)
        }
        (Form::Plain(at), None) if at == At::default() => {
            let done = unsafe { with_hosted(hosted, |h| loads::load(dev, pass, slot, h, opts)) };
            let Some(done) = done else { return BAD };
            slot_out(done, !hosted.is_null())
        }
        (Form::Weighted { of, front }, None) if pass == PASS_GUI => {
            slot_out(loads::load_weighted(dev, slot, of, front, opts), false)
        }
        _ => return BAD,
    };
    unsafe { out.write(went) };
    code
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

/// The text of a slot as Vulkan GLSL into `*out`, packed as a translated program: the shipped one, `hosted`'s in its place,
/// or, for a dispatch under [`TEXT_LIVE`], what a load would build first. `variant` as for [`cxrs_prog_load`]. 1, or 2 when
/// a dispatch's override was stood down for the shipped text; 0 with nothing written for a bad argument or a slot not loaded
/// by it. **Thread:** any; [`TEXT_LIVE`] is the game's.
///
/// # Safety
/// `hosted` as in [`cxrs_prog_load`]; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_slot_text(
    pass: u8,
    slot: u32,
    variant: u32,
    hosted: *const HostedIn,
    flags: u32,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let Some(Form::Plain(at)) = Form::of(variant) else { return 0 };
    let text = if hosted.is_null() && dispatch::find(pass, slot).is_some() {
        let from = if flags & TEXT_LIVE != 0 { From::Chain } else { From::Embedded };
        dispatch::text(pass, slot, at, from, device(flags))
    } else {
        unsafe { with_hosted(hosted, |h| loads::text(pass, slot, h, device(flags))) }.flatten().map(|t| (t, false))
    };
    let Some((t, stood_down)) = text else { return 0 };
    unsafe { out.write(vec_to_buf(pack_program(&t))) };
    1 + u8::from(stood_down)
}

/// How a pass's build went, for [`cxrs_prog_load_stage_pass`]; the buffers are the caller's to free.
#[repr(C)]
#[derive(Default)]
pub struct StagePassOut {
    pub made: ProgOut,
    /// The workgroup's side along each axis.
    pub group: [i32; 3],
}

/// Runs `f` over the pass `texts` names; `None` for one that cannot be read.
///
/// # Safety
/// `texts` null or readable, each valid for its length.
unsafe fn with_pass<T>(texts: *const [Text; 3], f: impl FnOnce(&Pass) -> T) -> Option<T> {
    if !out_ok(texts.cast_mut()) {
        return None;
    }
    let [resref, what, list] = unsafe { *texts }.map(|t| unsafe { text_in(t.ptr, t.len) });
    let list = images(list?);
    Some(f(&Pass { resref: resref?, what: what?, images: &list }))
}

/// Builds a pass a native stage declares as a pipeline of the caller's: `texts` are its resref, its name in the log and the
/// images of its stage, as [`HostedIn::images`]. 1 with how it went in `*out`; 0, said, when it was refused. The shim wakes
/// the pipeline linker after. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `texts` readable and each valid for its length; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_load_stage_pass(
    dev: *const Device,
    texts: *const [Text; 3],
    flags: u32,
    out: *mut StagePassOut,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(StagePassOut::default()) };
    let dev = unsafe { dev_in(dev) };
    let made = unsafe { with_pass(texts, |p| stage_pass::load(dev, p, device(flags), &Shaderc)) }.flatten();
    let Some(m) = made else { return 0 };
    unsafe { out.write(StagePassOut { made: made_out(m.declares, &m.layout, m.pipe), group: m.group }) };
    1
}

/// The text of such a pass in the shipped wrapper as Vulkan GLSL into `*out`, packed as a translated program. 1; 0 with
/// nothing written for a bad argument. **Thread:** any.
///
/// # Safety
/// `texts` readable and each valid for its length; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_stage_pass_text(texts: *const [Text; 3], flags: u32, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let Some(t) = (unsafe { with_pass(texts, |p| stage_pass::text(p, device(flags))) }) else { return 0 };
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

/// Vulkan GLSL `src` as compute slot `slot` of `pass` would build it into `*out`: 2 by an author's module for the slot's
/// file, 1 by the compiler; 0 with nothing written when neither made one. For the checks. **Thread:** game.
///
/// # Safety
/// `src` valid for `len` bytes; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_stage_module(pass: u8, slot: u32, src: *const u8, len: usize, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let Some(src) = (unsafe { text_in(src, len) }) else { return 0 };
    let Ok((module, authored)) = dispatch::stage(pass, slot, src, device(0), &Shaderc) else { return 0 };
    unsafe { out.write(vec_to_buf(module)) };
    1 + u8::from(authored)
}

/// Why `module` cannot stand in for the compute stage `host`, or for a `fragment` stage that declares the same, into
/// `*out`: 1; 0 with nothing written when it can. For the checks. **Thread:** any.
///
/// # Safety
/// `module` and `host` valid for their lengths; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_module_refusal(
    module: *const u8,
    module_len: usize,
    fragment: u8,
    host: *const u8,
    host_len: usize,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let kind = if fragment != 0 { authored::Kind::Fragment } else { authored::Kind::Compute };
    let why = match (unsafe { bytes_in(module, module_len) }, unsafe { text_in(host, host_len) }) {
        (Some(m), Some(h)) => {
            authored::refusal(m, kind, &glsl_translate_compute(h, &BTreeMap::new(), &[], 0, false).opaques)
        }
        _ => Some("a bad argument".into()),
    };
    unsafe { give(why, out) }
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
