//! The C ABI of the program table (`cx_core::alloy::shader::program`): a program's text by its number, that text as
//! Vulkan GLSL, and the binding tables and text edits the shim's remaining builders share with it.
//!
//! [`cxrs_prog_get`] builds one on a device (`cx_alloy::programs::graphics`) and answers a handle; [`cxrs_prog_layout`] is what
//! the shim still needs to fill and bind it.
//!
//! **Thread.** The calls that take a device, and [`cxrs_prog_text`], are the game's thread's; for the shipped text
//! ([`TEXT_EMBEDDED`]) any thread may ask, and off the game's the resource chain is not reached. The rest run on any thread
//! and take nothing but text.

use alloc::string::String;

use cx_alloy::programs::build::Shaderc;
use cx_alloy::programs::graphics::{self, Ask, Form, Got};
use cx_alloy::programs::source::{self as chain, HostLog, with_chain, with_chain_if_here};
use cx_core::alloy::shader::edits;
use cx_core::alloy::shader::program::{self, DeviceOpts, Id, Key, Opts, ResolvedText, Variant};
use cx_core::alloy::shader::units::Units;
use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_vk::Device;

use super::pass::{bytes_in, dev_in, out_ok};
use super::program_slots::layout_buf;
use super::shader::{Text, give, text_in};
use crate::graphics::vk_glsl::{P16GlslBuf, pack_program, pack_units, unpack_units, vec_to_buf};

/// Take the shipped stages, whatever overrides them.
pub const TEXT_EMBEDDED: u32 = 1;
/// Hold the log lines back.
pub const TEXT_QUIET: u32 = 2;

/// [`cxrs_prog_text`] wrote a program's stages.
pub const TEXT_OK: u32 = 1;
/// An override was read and stood down for the shipped stages by the program's own contract.
pub const TEXT_FELL_BACK: u32 = 2;

/// A flag of the calls that translate: uniform blocks that can be are laid out `scalar` (the shim's `VkGlsl.ScalarBlocks`).
pub const GET_SCALAR_BLOCKS: u32 = 1;
/// [`cxrs_prog_get`]: the shipped stages alone.
pub const GET_EMBEDDED: u32 = 2;
/// [`cxrs_prog_get`]: an override that does not build gives way to nothing.
pub const GET_NO_FALLBACK: u32 = 4;
/// [`cxrs_prog_build`]: the pair keeps GL's window depth.
pub const GET_GL_DEPTH: u32 = 8;
/// [`cxrs_prog_build`]: its vertex stage takes the wash's pull.
pub const GET_PULL: u32 = 16;
/// [`cxrs_prog_build`]: its fragment stage is compiled with exact arithmetic.
pub const GET_EXACT: u32 = 32;

/// [`ProgGot::says`]: there is a program, which the handle names but for one the self-checks' seam took.
pub const GOT_MADE: u32 = 1;
/// [`ProgGot::says`]: it is of the shipped stages.
pub const GOT_EMBEDDED: u32 = 2;

/// How a request for a program went; the buffer is the caller's to free.
#[repr(C)]
#[derive(Default)]
pub struct ProgGot {
    pub handle: u64,
    /// The names each lost override is counted under, a line each.
    pub lost: P16GlslBuf,
    /// `GOT_*`.
    pub says: u32,
}

impl From<Got> for ProgGot {
    fn from(g: Got) -> Self {
        let lost = g.lost.iter().flat_map(|l| [l.as_str(), "\n"]).collect::<String>();
        let says = if g.made { GOT_MADE } else { 0 } | if g.embedded { GOT_EMBEDDED } else { 0 };
        Self { handle: g.handle, lost: vec_to_buf(lost.into_bytes()), says }
    }
}

const fn device(flags: u32) -> DeviceOpts {
    DeviceOpts { scalar_blocks: flags & GET_SCALAR_BLOCKS != 0 }
}

/// Builds program `id` in form `variant` as `flags` say (`GET_*`): the resource chain's text, then what its ladder has
/// after it, each refusal said. `held` is a program this one may stand in for, or 0: it is answered itself when its text is
/// still the one asked for, and else stays the caller's. How it went into `*out`, whose handle is the caller's to free.
/// **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_get(
    dev: *const Device,
    id: u32,
    variant: u32,
    flags: u32,
    held: u64,
    out: *mut ProgGot,
) {
    if !out_ok(out) {
        return;
    }
    unsafe { out.write(ProgGot::default()) };
    let Some(key) = key(id, variant).filter(|k| k.id != Id::ContentLit) else { return };
    let ask = Ask { embedded: flags & GET_EMBEDDED != 0, no_fallback: flags & GET_NO_FALLBACK != 0 };
    let got = graphics::get(unsafe { dev_in(dev) }, key, ask, held, device(flags), &Shaderc);
    unsafe { out.write(got.into()) };
}

/// The program after `handle`, one whose pipeline the device refused and which is freed: the shipped stages', when it was not
/// built of those. As [`cxrs_prog_get`]. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_next(dev: *const Device, handle: u64, flags: u32, out: *mut ProgGot) {
    if !out_ok(out) {
        return;
    }
    unsafe { out.write(ProgGot::default()) };
    let Some(dev) = (unsafe { dev_in(dev) }) else { return };
    unsafe { out.write(graphics::next(dev, handle, device(flags), &Shaderc).into()) };
}

/// Builds the pair the shim gives: `texts` are its label and its two stages as GL would compile them, `units` (`units_len`
/// bytes, packed) the binding of every sampler without one, `flags` how it is translated (`GET_*`). As
/// [`cxrs_prog_get`]. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `texts` readable and each valid for its length; `units` valid for its length; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_build(
    dev: *const Device,
    texts: *const [Text; 3],
    units: *const u8,
    units_len: usize,
    flags: u32,
    out: *mut ProgGot,
) {
    if !out_ok(out) {
        return;
    }
    unsafe { out.write(ProgGot::default()) };
    if !out_ok(texts.cast_mut()) {
        return;
    }
    let [Some(label), Some(vs), Some(fs)] = unsafe { *texts }.map(|t| unsafe { text_in(t.ptr, t.len) }) else { return };
    let (Some(units), Some(dev)) = (unsafe { bytes_in(units, units_len) }, unsafe { dev_in(dev) }) else { return };
    let form = Form {
        gl_depth: flags & GET_GL_DEPTH != 0,
        pull: flags & GET_PULL != 0,
        exact: flags & GET_EXACT != 0,
    };
    let got = graphics::of_text(dev, label, (vs, fs), &unpack_units(units), form, device(flags), &Shaderc);
    unsafe { out.write(got.into()) };
}

/// Frees program `handle` and its modules; the pipelines made of them are the caller's. 1; 0 for one that is not held.
/// **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_free(dev: *const Device, handle: u64) -> u8 {
    u8::from(unsafe { dev_in(dev) }.is_some_and(|d| graphics::free(d, handle)))
}

/// [`cxrs_prog_current`]: an override was read that broke the program's own contract.
pub const CURRENT_FELL_BACK: u32 = 4;

/// Whether program `handle`'s text is still what the resource chain gives: 1 for the text as GL would compile it, 2 for it as
/// Vulkan GLSL, [`CURRENT_FELL_BACK`]. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_current(dev: *const Device, handle: u64, flags: u32) -> u32 {
    let Some(dev) = (unsafe { dev_in(dev) }) else { return 0 };
    let (same, fell_back) = graphics::current(dev, handle, device(flags));
    same | if fell_back.is_some() { CURRENT_FELL_BACK } else { 0 }
}

/// What the shim fills and binds of a program; the buffers are the caller's to free. Until the shim no longer does.
#[repr(C)]
#[derive(Default)]
pub struct ProgLayoutOut {
    /// What the log calls it.
    pub label: P16GlslBuf,
    /// What it declares, packed as a translated program with no text.
    pub declared: P16GlslBuf,
    /// Its loose block as [`super::program_slots::ProgOut::layout`] has one.
    pub layout: P16GlslBuf,
    /// The modules: vertex, fragment, task, mesh, geometry.
    pub shaders: [u32; 5],
    /// The optional attachments its fragment stage writes (`cx_alloy::programs::graphics::WRITES_*`).
    pub writes: u32,
}

/// What program `handle` declares, into `*out`. 1; 0 with nothing written for one that is not held: a handle whose program
/// was freed or whose device is gone finds none. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_layout(dev: *const Device, handle: u64, out: *mut ProgLayoutOut) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(ProgLayoutOut::default()) };
    let Some(dev) = (unsafe { dev_in(dev) }) else { return 0 };
    let read = graphics::with(dev, handle, |v| ProgLayoutOut {
        label: vec_to_buf(v.label.as_bytes().to_vec()),
        declared: vec_to_buf(pack_program(v.declares)),
        layout: layout_buf(v.layout),
        shaders: v.shaders.map(|s| s.0),
        writes: v.writes,
    });
    let Some(read) = read else { return 0 };
    unsafe { out.write(read) };
    1
}

fn key(id: u32, variant: u32) -> Option<Key> {
    Some(Key { id: Id::of(id)?, variant: Variant::of(variant)? })
}

/// Program `id`'s stages in form `variant`, as GL would compile them, packed into `*out` as a translated program is (a
/// mesh program's in its task and mesh fields, the lightmap bake's geometry stage in the compute one). `TEXT_*` bits;
/// without [`TEXT_OK`] the packed error says why there is no text, and nothing is written for a bad argument. **Thread:** game; any with [`TEXT_EMBEDDED`].
///
/// # Safety
/// `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_text(id: u32, variant: u32, flags: u32, out: *mut P16GlslBuf) -> u32 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let Some(key) = key(id, variant) else { return 0 };
    let (embedded, quiet) = (flags & TEXT_EMBEDDED != 0, flags & TEXT_QUIET != 0);
    let sizes = chain::sizes();
    let opts = Opts { embedded, quiet, sizes: &sizes };
    let done = if embedded {
        with_chain_if_here(quiet, |c| program::resolve(key, opts, c, &mut HostLog))
    } else {
        with_chain(quiet, |c| program::resolve(key, opts, c, &mut HostLog))
    };
    let (packed, says) = match done {
        Ok(t) => {
            let says = TEXT_OK | if t.fell_back { TEXT_FELL_BACK } else { 0 };
            let (vs, ms) = if t.task.is_empty() { (t.vs, String::new()) } else { (String::new(), t.vs) };
            (GlslProgramOut { vs, ms, ts: t.task, fs: t.fs, cs: t.geom, ..Default::default() }, says)
        }
        Err(why) => (GlslProgramOut { error: Some(why.into()), ..Default::default() }, 0),
    };
    unsafe { out.write(vec_to_buf(pack_program(&packed))) };
    says
}

/// The stages [`cxrs_prog_text`] gave for program `id` as Vulkan GLSL, packed into `*out`: the task stage (empty but for a
/// mesh program), the vertex or mesh stage, the fragment stage. 1; 0 with nothing written for a bad argument. **Thread:** any.
///
/// # Safety
/// `texts` readable and each valid for its length; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_translate(
    id: u32,
    variant: u32,
    scalar_blocks: u8,
    texts: *const [Text; 3],
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) || !out_ok(texts.cast_mut()) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let [Some(task), Some(vs), Some(fs)] = unsafe { *texts }.map(|t| unsafe { text_in(t.ptr, t.len) }) else { return 0 };
    let Some(key) = key(id, variant) else { return 0 };
    let text = ResolvedText { task: task.into(), vs: vs.into(), fs: fs.into(), ..ResolvedText::default() };
    let done = program::translate(key, &text, DeviceOpts { scalar_blocks: scalar_blocks != 0 });
    unsafe { out.write(vec_to_buf(pack_program(&done))) };
    1
}

/// Binding table `table` (`Units`: 0 the world's, 1 grass, 2 the hosted sky's) packed into `*out` as the translator takes
/// one. The names in it; 0 with nothing written for no such table. **Thread:** any.
///
/// # Safety
/// `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_units(table: u32, out: *mut P16GlslBuf) -> usize {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let Some(units) = Units::of(table).map(Units::table) else { return 0 };
    unsafe { out.write(vec_to_buf(pack_units(&units))) };
    units.len()
}

/// [`cxrs_prog_edit`]: the samplers read by handle, `vs` the half that writes the record index.
pub const EDIT_BINDLESS: u32 = 0;
/// [`cxrs_prog_edit`]: the lit stage as the deferred twin.
pub const EDIT_DEFERRED: u32 = 1;
/// [`cxrs_prog_edit`]: the lit stage without its soft sun.
pub const EDIT_NO_SUN_SOFT: u32 = 2;

/// The second of `texts`, a fragment stage, after edit `edit` (`EDIT_*`; the first, its vertex stage, is read by the
/// bindless one alone), into `*out`. 1; 0 with
/// nothing written when it stands as it is, or for a bad argument. **Thread:** any.
///
/// # Safety
/// `texts` readable and each valid for its length; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_edit(edit: u32, texts: *const [Text; 2], out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) || !out_ok(texts.cast_mut()) {
        return 0;
    }
    let [Some(vs), Some(fs)] = unsafe { *texts }.map(|t| unsafe { text_in(t.ptr, t.len) }) else { return 0 };
    let done = match edit {
        EDIT_BINDLESS => Some(edits::bindless(vs, fs)),
        EDIT_DEFERRED => Some(edits::deferred(fs)),
        EDIT_NO_SUN_SOFT => Some(edits::without_sun_soft(fs)),
        _ => None,
    };
    unsafe { give(done.filter(|t| t != fs), out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::vk_glsl::cxrs_p16_glsl_buf_free;

    fn free(b: P16GlslBuf) -> usize {
        unsafe { cxrs_p16_glsl_buf_free(b.ptr, b.len, b.cap) };
        b.len
    }

    const NONE: Text = Text { ptr: core::ptr::null(), len: 0 };
    const BAD: Text = Text { ptr: core::ptr::null(), len: 1 };

    fn text(s: &str) -> Text {
        Text { ptr: s.as_ptr(), len: s.len() }
    }

    #[test]
    fn a_program_crosses_by_number() {
        let mut out = P16GlslBuf::default();
        let id = Id::Beams as u32;
        assert_eq!(unsafe { cxrs_prog_text(id, 0xff, TEXT_EMBEDDED | TEXT_QUIET, &mut out) }, TEXT_OK);
        assert!(free(out) > 100);
        let (vs, fs) = ("#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n", "#version 460 core\nvoid main() { }\n");
        assert_eq!(unsafe { cxrs_prog_translate(id, 0xff, 0, &[NONE, text(vs), text(fs)], &mut out) }, 1);
        assert!(free(out) > vs.len() + fs.len());
        assert!(unsafe { cxrs_prog_units(0, &mut out) } > 40);
        assert!(free(out) > 400);
        assert_eq!(unsafe { cxrs_prog_edit(EDIT_DEFERRED, &[NONE, text(fs)], &mut out) }, 1);
        assert_eq!(free(out), fs.len() + "#define CX_DEFERRED 1\n#define CX_GBUF_OUT 1\n".len());
        assert_eq!(unsafe { cxrs_prog_edit(EDIT_NO_SUN_SOFT, &[NONE, text(fs)], &mut out) }, 0);
    }

    #[test]
    fn a_program_is_not_built_without_a_device_or_a_name() {
        let (mut got, mut lay) = (ProgGot { handle: 9, ..ProgGot::default() }, ProgLayoutOut::default());
        let none = core::ptr::null();
        unsafe {
            cxrs_prog_get(none, Id::Beams as u32, 0xff, 0, 0, &mut got);
            assert_eq!((got.handle, got.says), (0, 0));
            for id in [9999, Id::ContentLit as u32] {
                cxrs_prog_get(none, id, 0xff, 0, 0, &mut got);
                assert_eq!((got.handle, got.says, free(core::mem::take(&mut got.lost))), (0, 0, 0));
            }
            cxrs_prog_get(none, 0, 0xff, 0, 0, core::ptr::null_mut());
            cxrs_prog_next(none, 1, 0, &mut got);
            cxrs_prog_next(none, 1, 0, core::ptr::null_mut());
            cxrs_prog_build(none, core::ptr::null(), core::ptr::null(), 0, 0, &mut got);
            cxrs_prog_build(none, &[text("a"), BAD, NONE], core::ptr::null(), 0, 0, &mut got);
            cxrs_prog_build(none, &[NONE; 3], core::ptr::null(), 0, 0, &mut got);
            assert_eq!((got.handle, got.says), (0, 0));
            assert_eq!(cxrs_prog_free(none, 1), 0);
            assert_eq!(cxrs_prog_current(none, 1, 0), 0);
            assert_eq!(cxrs_prog_layout(none, 1, &mut lay), 0);
            assert_eq!(cxrs_prog_layout(none, 1, core::ptr::null_mut()), 0);
        }
        assert_eq!(lay.shaders, [0; 5]);
    }

    #[test]
    fn bad_arguments_are_refused() {
        let (mut out, null) = (P16GlslBuf::default(), core::ptr::null_mut());
        unsafe {
            assert_eq!(cxrs_prog_text(0, 0xff, TEXT_EMBEDDED, null), 0);
            assert_eq!(cxrs_prog_text(9999, 0xff, TEXT_EMBEDDED, &mut out), 0);
            assert_eq!(cxrs_prog_text(0, 1, TEXT_EMBEDDED, &mut out), 0);
            assert_eq!(cxrs_prog_translate(0, 0xff, 0, &[NONE, BAD, NONE], &mut out), 0);
            assert_eq!(cxrs_prog_translate(9999, 0xff, 0, &[NONE, NONE, NONE], &mut out), 0);
            assert_eq!(cxrs_prog_translate(0, 0xff, 0, &[NONE, NONE, NONE], null), 0);
            assert_eq!(cxrs_prog_translate(0, 0xff, 0, core::ptr::null(), &mut out), 0);
            assert_eq!(cxrs_prog_edit(0, core::ptr::null(), &mut out), 0);
            assert_eq!(cxrs_prog_units(9, &mut out), 0);
            assert_eq!(cxrs_prog_units(0, null), 0);
            assert_eq!(cxrs_prog_edit(EDIT_BINDLESS, &[NONE, BAD], &mut out), 0);
            assert_eq!(cxrs_prog_edit(99, &[NONE, NONE], &mut out), 0);
            assert_eq!(cxrs_prog_edit(0, &[NONE, NONE], null), 0);
        }
        assert!(out.ptr.is_null());
    }
}
