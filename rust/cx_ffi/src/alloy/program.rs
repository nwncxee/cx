//! The C ABI of the program table (`cx_core::alloy::shader::program`): a program's text by its number, that text as
//! Vulkan GLSL, and the binding tables and text edits the shim's remaining builders share with it.
//!
//! **Thread.** [`cxrs_prog_text`] is the game's thread's; for the shipped text ([`TEXT_EMBEDDED`]) any thread may ask, and
//! off the game's the resource chain is not reached. The rest run on any thread and take nothing but text.

use alloc::string::String;

use cx_alloy::programs::source::{self as chain, HostLog, with_chain, with_chain_if_here};
use cx_core::alloy::shader::edits;
use cx_core::alloy::shader::program::{self, DeviceOpts, Id, Key, Opts, ResolvedText, Variant};
use cx_core::alloy::shader::units::Units;
use cx_core::graphics::vk::glsl::GlslProgramOut;

use super::pass::out_ok;
use super::shader::{Text, give, text_in};
use crate::graphics::vk_glsl::{P16GlslBuf, pack_program, pack_units, vec_to_buf};

/// Take the shipped stages, whatever overrides them.
pub const TEXT_EMBEDDED: u32 = 1;
/// Hold the log lines back.
pub const TEXT_QUIET: u32 = 2;

/// [`cxrs_prog_text`] wrote a program's stages.
pub const TEXT_OK: u32 = 1;
/// An override was read and stood down for the shipped stages by the program's own contract.
pub const TEXT_FELL_BACK: u32 = 2;

fn key(id: u32, variant: u32) -> Option<Key> {
    Some(Key { id: Id::of(id)?, variant: Variant::of(variant)? })
}

/// Program `id`'s stages in form `variant`, as GL would compile them, packed into `*out` as a translated program is (a
/// mesh program's in its task and mesh fields). `TEXT_*` bits; without [`TEXT_OK`] the packed error says why there is no
/// text, and nothing is written for a bad argument. **Thread:** game; any with [`TEXT_EMBEDDED`].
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
            (GlslProgramOut { vs, ms, ts: t.task, fs: t.fs, ..Default::default() }, says)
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
    let text = ResolvedText { task: task.into(), vs: vs.into(), fs: fs.into(), fell_back: false };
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
