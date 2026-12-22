//! The C ABI of the shader text path (`cx_core::alloy::shader`): the embedded texts, include expansion and the library
//! swap, whose `.shd` overrides come from a callback into the shim.
//!
//! **Thread:** any. [`cxrs_shd_content`] calls `ask` back on the calling thread, inside the call and holding no lock,
//! so what `ask` may touch is the caller's to know: a lookup that reads the engine's resources is the game thread's.

use alloc::string::String;
use alloc::vec::Vec;

use cx_core::alloy::shader::{Log, source, texts};
use cx_host::runtime::log;

use super::pass::{bytes_in, out_ok};
use crate::graphics::vk_glsl::{P16GlslBuf, vec_to_buf};

/// The host's log.
struct HostLog;

impl Log for HostLog {
    fn info(&mut self, line: &str) {
        log::global_info(line);
    }

    fn always(&mut self, line: &str) {
        log::global_always(line);
    }
}

/// UTF-8 in: `None` for a bad pointer or bytes that are not UTF-8.
///
/// # Safety
/// As [`bytes_in`].
unsafe fn text_in<'a>(ptr: *const u8, len: usize) -> Option<&'a str> {
    core::str::from_utf8(unsafe { bytes_in(ptr, len) }?).ok()
}

/// What a callback answers through [`cxrs_shd_reply`]; the shim holds the pointer for the callback only.
#[derive(Default)]
pub struct Reply(Option<String>);

/// Asks the shim for the text of `<name>.shd`: it calls [`cxrs_shd_reply`] once with it, or not at all for none.
pub type AskFn = unsafe extern "C" fn(ctx: usize, name: *const u8, len: usize, reply: *mut Reply);

/// Answers a callback with `len` bytes of UTF-8, copied. 1 when taken; 0 (nothing answered) for a bad pointer or
/// bytes that are not UTF-8.
///
/// # Safety
/// `reply` is the pointer the running callback was handed; `text` valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_reply(reply: *mut Reply, text: *const u8, len: usize) -> u8 {
    if !out_ok(reply) {
        return 0;
    }
    let Some(t) = (unsafe { text_in(text, len) }) else { return 0 };
    unsafe { (*reply).0 = Some(t.into()) };
    1
}

/// Embedded file `name` (`cx_ownlit_fs.glsl`) into `*out` (freed with `cxrs_p16_glsl_buf_free`), its includes spliced
/// when `expand` is set. 1 when there is such a file; `expand` logs one that is missing.
///
/// # Safety
/// `name` valid for `len` bytes; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_embedded(name: *const u8, len: usize, expand: u8, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let Some(name) = (unsafe { text_in(name, len) }) else { return 0 };
    let text = if expand != 0 {
        source::get(name, &mut HostLog)
    } else {
        String::from(texts::embedded(name).unwrap_or(""))
    };
    let found = !text.is_empty();
    unsafe { out.write(vec_to_buf(text.into_bytes())) };
    u8::from(found)
}

/// Every embedded file's name into `*out`, a line feed after each, in ordinal order. The count.
///
/// # Safety
/// `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_names(out: *mut P16GlslBuf) -> usize {
    if !out_ok(out) {
        return 0;
    }
    let mut all = Vec::new();
    for n in texts::names() {
        all.extend_from_slice(n.as_bytes());
        all.push(b'\n');
    }
    unsafe { out.write(vec_to_buf(all)) };
    texts::names().len()
}

/// A content override's text (`src`, from `<name>.shd`) with its includes spliced, into `*out`. 1; 0 with nothing
/// written for a text past the budget (logged) or a bad argument.
///
/// # Safety
/// `src` and `name` valid for their lengths; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_expand(
    src: *const u8,
    src_len: usize,
    name: *const u8,
    name_len: usize,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let (Some(src), Some(name)) = (unsafe { text_in(src, src_len) }, unsafe { text_in(name, name_len) }) else { return 0 };
    let Some(text) = source::expand(src, name, &mut HostLog) else { return 0 };
    unsafe { out.write(vec_to_buf(text.into_bytes())) };
    1
}

/// `src` with every bracketed library `ask` answers for swapped in, into `*out`. 1; 0 with nothing written when `src`
/// stands as it is: nothing supplied, the budget passed (logged) or a bad argument.
///
/// # Safety
/// `src` valid for `len` bytes; `ask` takes `ctx` and answers as [`AskFn`] says; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_content(
    src: *const u8,
    len: usize,
    ask: Option<AskFn>,
    ctx: usize,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let (Some(src), Some(ask)) = (unsafe { text_in(src, len) }, ask) else { return 0 };
    let mut lookup = |name: &str| {
        let mut reply = Reply::default();
        // SAFETY: the caller vouches for `ask`; `reply` outlives the call and nothing else touches it meanwhile
        unsafe { ask(ctx, name.as_ptr(), name.len(), &raw mut reply) };
        reply.0
    };
    let Some(text) = source::content(src, &mut lookup, &mut HostLog) else { return 0 };
    unsafe { out.write(vec_to_buf(text.into_bytes())) };
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::vk_glsl::cxrs_p16_glsl_buf_free;

    fn take(b: P16GlslBuf) -> String {
        if b.ptr.is_null() {
            return String::new();
        }
        let s = String::from(core::str::from_utf8(unsafe { bytes_in(b.ptr, b.len) }.unwrap()).unwrap());
        unsafe { cxrs_p16_glsl_buf_free(b.ptr, b.len, b.cap) };
        s
    }

    /// Answers `cx_leaf` with the text `ctx` points at, and nothing else.
    unsafe extern "C" fn leaf(ctx: usize, name: *const u8, len: usize, reply: *mut Reply) {
        let text = unsafe { *core::ptr::with_exposed_provenance::<&str>(ctx) };
        if unsafe { text_in(name, len) } == Some("cx_leaf") {
            assert_eq!(unsafe { cxrs_shd_reply(reply, text.as_ptr(), text.len()) }, 1);
        }
    }

    #[test]
    fn a_library_is_swapped_through_the_callback() {
        const SRC: &str = "a\n//@cx-lib cx_leaf\nold\n//@cx-end cx_leaf\nb";
        let text = "new";
        let ctx = (&raw const text).expose_provenance();
        let mut out = P16GlslBuf::default();
        assert_eq!(unsafe { cxrs_shd_content(SRC.as_ptr(), SRC.len(), Some(leaf), ctx, &mut out) }, 1);
        assert_eq!(take(out), SRC.replace("old", "new"));
        let other = SRC.replace("cx_leaf", "cx_other");
        let mut out = P16GlslBuf::default();
        assert_eq!(unsafe { cxrs_shd_content(other.as_ptr(), other.len(), Some(leaf), ctx, &mut out) }, 0);
        assert!(out.ptr.is_null());
    }

    #[test]
    fn embedded_texts_and_names_cross() {
        let mut out = P16GlslBuf::default();
        let n = unsafe { cxrs_shd_names(&mut out) };
        let names = take(out);
        assert_eq!(names.lines().count(), n);
        assert!(names.lines().any(|l| l == "cx_ownlit_fs.glsl"));
        let name = "cx_ownlit_fs.glsl";
        for (expand, has) in [(0, "#include \""), (1, source::LIB_MARK)] {
            let mut out = P16GlslBuf::default();
            assert_eq!(unsafe { cxrs_shd_embedded(name.as_ptr(), name.len(), expand, &mut out) }, 1);
            assert!(take(out).contains(has));
        }
        let mut out = P16GlslBuf::default();
        assert_eq!(unsafe { cxrs_shd_embedded(b"nope".as_ptr(), 4, 1, &mut out) }, 0);
        assert!(out.ptr.is_null());
        let src = "#include \"cx_depthlin.glsl\"\n";
        assert_eq!(unsafe { cxrs_shd_expand(src.as_ptr(), src.len(), name.as_ptr(), name.len(), &mut out) }, 1);
        assert!(take(out).starts_with("//@cx-lib cx_depthlin\n"));
    }

    #[test]
    fn bad_arguments_are_refused() {
        let null = core::ptr::null();
        let mut out = P16GlslBuf::default();
        unsafe {
            assert_eq!(cxrs_shd_reply(core::ptr::null_mut(), null, 0), 0);
            assert_eq!(cxrs_shd_reply(&mut Reply::default(), [0xFFu8].as_ptr(), 1), 0);
            assert_eq!(cxrs_shd_embedded(null, 4, 1, &mut out), 0);
            assert_eq!(cxrs_shd_embedded(null, 4, 1, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_shd_names(core::ptr::null_mut()), 0);
            assert_eq!(cxrs_shd_expand(null, 1, null, 0, &mut out), 0);
            assert_eq!(cxrs_shd_content(null, 0, None, 0, &mut out), 0);
        }
        assert!(out.ptr.is_null());
    }
}
