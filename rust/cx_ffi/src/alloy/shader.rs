//! The C ABI of the shader text path: the embedded texts, include expansion and library swap
//! (`cx_core::alloy::shader`), and the live resource chain overrides come from (`cx_alloy::programs::source`).
//!
//! **Thread.** [`cxrs_shd_embedded`], [`cxrs_shd_names`], [`cxrs_shd_expand`], [`cxrs_shd_content`],
//! [`cxrs_shd_blocks_safe`] and [`cxrs_shd_pass_safe`] run on any thread; `content` calls `ask` back on the caller's,
//! inside the call. [`cxrs_shd_override`], [`cxrs_shd_swap`], [`cxrs_shd_lib`] and [`cxrs_shd_pair`] read the resource
//! chain and are the game's thread's, as [`cxrs_shd_chain_text`], [`cxrs_shd_content_stage`] and [`cxrs_shd_main_text`] are: once [`cxrs_shd_game_thread`] has named it, a call on another one gets the embedded
//! text and never reaches the shim. No lock is held across a callback.

use alloc::string::String;
use alloc::vec::Vec;

use cx_alloy::programs::source::{self as chain, HostLog, ReadFn, RegionFn, Reply, with_chain, with_chain_if_here};
use cx_core::alloy::shader::overrides::{self, Stage};
use cx_core::alloy::shader::splice::{self, Ask};
use cx_core::alloy::shader::tokens::{self, Sizes};
use cx_core::alloy::shader::{source, texts};

use super::pass::{bytes_in, out_ok};
use crate::graphics::vk_glsl::{P16GlslBuf, vec_to_buf};

/// UTF-8 in: `None` for a bad pointer or bytes that are not UTF-8.
///
/// # Safety
/// As [`bytes_in`].
pub(super) unsafe fn text_in<'a>(ptr: *const u8, len: usize) -> Option<&'a str> {
    core::str::from_utf8(unsafe { bytes_in(ptr, len) }?).ok()
}

/// Asks the shim for the text of `<name>.shd`: it calls [`cxrs_shd_reply`] once with it, or not at all for none.
pub type AskFn = unsafe extern "C" fn(ctx: usize, name: *const u8, len: usize, reply: *mut Reply);

/// Answers a callback with `len` bytes, copied. 1 when taken; 0 (nothing answered) for a bad pointer. **Thread:** the
/// callback's.
///
/// # Safety
/// `reply` is the pointer the running callback was handed; `bytes` valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_reply(reply: *mut Reply, bytes: *const u8, len: usize) -> u8 {
    if !out_ok(reply) {
        return 0;
    }
    let Some(b) = (unsafe { bytes_in(bytes, len) }) else { return 0 };
    unsafe { (*reply).0 = Some(b.to_vec()) };
    1
}

/// Registers the shim's reader of the resource chain and its translator of content regions, once a process. 1; 0 for
/// either missing or a pair held already. **Thread:** the one the extender starts on, before any other call here.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_shd_set_source(read: Option<ReadFn>, region: Option<RegionFn>) -> u8 {
    u8::from(read.zip(region).is_some_and(|(read, region)| chain::set_reader(read, region)))
}

/// The sizes a stage's tokens stand for from here on. 1; 0 for a bad pointer. **Thread:** any.
///
/// # Safety
/// `sizes` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_sizes(sizes: *const Sizes) -> u8 {
    if !out_ok(sizes.cast_mut()) {
        return 0;
    }
    chain::set_sizes(unsafe { *sizes });
    1
}

/// The calling thread is the game's. **Thread:** the game's, before a worker that builds shader text starts.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_shd_game_thread() {
    chain::claim_game_thread();
}

/// A module or content edge, or a shader reload: every override answer kept is dropped. **Thread:** any.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_shd_edge() {
    chain::edge();
}

/// Whether override regions keep their stub for the rest of the module, a content copy in one having broken a program: set for
/// `set` 1, cleared for 0, only read for anything else. What it was. **Thread:** any.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_shd_stub(set: u8) -> u8 {
    u8::from(match set {
        0 | 1 => chain::set_stub(set == 1),
        _ => chain::stubbed(),
    })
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
        String::from_utf8(reply.0?).ok()
    };
    let Some(text) = source::content(src, &mut lookup, &mut HostLog) else { return 0 };
    unsafe { out.write(vec_to_buf(text.into_bytes())) };
    1
}

/// Hands `text` over in `*out`: 1, or 0 with nothing written for none.
///
/// # Safety
/// `out` writable.
pub(super) unsafe fn give(text: Option<String>, out: *mut P16GlslBuf) -> u8 {
    let some = text.is_some();
    unsafe { out.write(vec_to_buf(text.unwrap_or_default().into_bytes())) };
    u8::from(some)
}

/// The text of `<name>.shd`, its includes spliced, into `*out`. 1; 0 with nothing written when the chain has no text for
/// it. `quiet` holds back the log line. **Thread:** game.
///
/// # Safety
/// `name` valid for `len` bytes; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_override(name: *const u8, len: usize, quiet: u8, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let name = unsafe { text_in(name, len) };
    unsafe { give(name.and_then(|n| with_chain(quiet != 0, |c| c.shd(n).text())), out) }
}

/// `src` with every bracketed library the chain holds swapped in, into `*out`. 1; 0 with nothing written when `src`
/// stands as it is. **Thread:** game.
///
/// # Safety
/// `src` valid for `len` bytes; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_swap(src: *const u8, len: usize, quiet: u8, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let src = unsafe { text_in(src, len) };
    unsafe { give(src.and_then(|s| with_chain(quiet != 0, |c| overrides::swap(s, c, &mut HostLog))), out) }
}

/// [`cxrs_shd_swap`], refused when it leaves the stage reading a uniform block's terms loose, which `what` is named in
/// the log for. **Thread:** game.
///
/// # Safety
/// `src` and `what` valid for their lengths; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_lib(
    src: *const u8,
    src_len: usize,
    what: *const u8,
    what_len: usize,
    quiet: u8,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let args = unsafe { text_in(src, src_len) }.zip(unsafe { text_in(what, what_len) });
    let quiet = quiet != 0;
    let text = args.and_then(|(s, w)| with_chain(quiet, |c| overrides::lib(s, c, w, quiet, &mut HostLog)));
    unsafe { give(text, out) }
}

/// One UTF-8 text in.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Text {
    pub ptr: *const u8,
    pub len: usize,
}

/// An overridable pair in.
#[repr(C)]
pub struct PairIn {
    pub vs_ref: Text,
    pub vs: Text,
    pub fs_ref: Text,
    pub fs: Text,
    /// What the log calls the pair.
    pub what: Text,
    /// Hold the log lines back.
    pub quiet: u8,
    /// Go back to the embedded pair when an override reads a uniform block's terms loose.
    pub check: u8,
}

/// [`cxrs_shd_pair`] wrote `*vs`.
pub const PAIR_VS: u8 = 1;
/// [`cxrs_shd_pair`] wrote `*fs`.
pub const PAIR_FS: u8 = 2;
/// A stage override won either stage.
pub const PAIR_STAGED: u8 = 4;

/// The pair `args` names once the chain has had its say: the stage overrides, then the libraries inside whichever text
/// won. A stage that is no longer its embedded text is written to its out and marked in the answer's `PAIR_*` bits.
/// **Thread:** game.
///
/// # Safety
/// `args` readable and every text in it valid for its length; `vs` and `fs` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_pair(args: *const PairIn, vs: *mut P16GlslBuf, fs: *mut P16GlslBuf) -> u8 {
    if !out_ok(vs) || !out_ok(fs) || vs == fs || !out_ok(args.cast_mut()) {
        return 0;
    }
    unsafe {
        vs.write(P16GlslBuf::default());
        fs.write(P16GlslBuf::default());
    }
    let a = unsafe { &*args };
    let text = |t: Text| unsafe { text_in(t.ptr, t.len) };
    let (Some(vs_ref), Some(vs_text), Some(fs_ref), Some(fs_text), Some(what)) =
        (text(a.vs_ref), text(a.vs), text(a.fs_ref), text(a.fs), text(a.what))
    else {
        return 0;
    };
    let v = Stage { resref: vs_ref, embedded: vs_text };
    let f = Stage { resref: fs_ref, embedded: fs_text };
    let quiet = a.quiet != 0;
    let p = with_chain(quiet, |c| match a.check {
        0 => overrides::read_pair(v, f, c, &mut HostLog),
        _ => overrides::pair(v, f, c, what, quiet, &mut HostLog),
    });
    let staged = if p.staged { PAIR_STAGED } else { 0 };
    unsafe { give(p.vs, vs) * PAIR_VS | give(p.fs, fs) * PAIR_FS | staged }
}

/// 1 when every Alloy uniform block `src` reads is the one the extender fills, `embedded` being the shipped text it
/// stands in for; 0 when it is not, or for a bad argument. **Thread:** any.
///
/// # Safety
/// `embedded` and `src` valid for their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_blocks_safe(
    embedded: *const u8,
    embedded_len: usize,
    src: *const u8,
    src_len: usize,
) -> u8 {
    let args = unsafe { text_in(embedded, embedded_len) }.zip(unsafe { text_in(src, src_len) });
    u8::from(args.is_some_and(|(e, s)| overrides::blocks_safe(e, s, &mut HostLog)))
}

/// [`cxrs_shd_blocks_safe`] for the `CxPass` block alone. **Thread:** any.
///
/// # Safety
/// `src` valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_pass_safe(src: *const u8, len: usize) -> u8 {
    u8::from(unsafe { text_in(src, len) }.is_some_and(|s| overrides::pass_safe(s, &mut HostLog)))
}

/// `src` with its sizing tokens expanded, into `*out`. 1; 0 with nothing written when it carries none. **Thread:** any.
///
/// # Safety
/// `src` valid for `len` bytes; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_tokens(src: *const u8, len: usize, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let src = unsafe { text_in(src, len) };
    let text = src.map(|s| tokens::expand(s, &chain::sizes()));
    unsafe { give(text.filter(|t| Some(t.as_str()) != src), out) }
}

/// A stage to finish.
#[repr(C)]
pub struct FinishIn {
    pub src: Text,
    /// What the log calls the program.
    pub what: Text,
    /// Hold the log lines back.
    pub quiet: u8,
    /// Ask the chain for the spliced regions at all.
    pub from_content: u8,
    /// Translate the content regions.
    pub host: u8,
    /// Expand the sizing tokens.
    pub tokens: u8,
}

/// `args`' stage with its vanilla regions spliced and its tokens expanded, into `*out`, and whether a spliced file is a
/// server's or a player's into `*content`. 1; 0 with nothing written when the text stands as it is, or for a bad argument.
/// **Thread:** any; off the game's the engine is not asked, so every region but the sky engine's own keeps its stub.
///
/// # Safety
/// `args` readable and every text in it valid for its length; `out` and `content` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_finish(args: *const FinishIn, out: *mut P16GlslBuf, content: *mut u8) -> u8 {
    if !out_ok(out) || !out_ok(content) || !out_ok(args.cast_mut()) {
        return 0;
    }
    unsafe {
        out.write(P16GlslBuf::default());
        content.write(0);
    }
    let a = unsafe { &*args };
    let (Some(src), Some(what)) = (unsafe { text_in(a.src.ptr, a.src.len) }, unsafe { text_in(a.what.ptr, a.what.len) })
    else {
        return 0;
    };
    let ask = Ask { what, quiet: a.quiet != 0, from_content: a.from_content != 0, host: a.host != 0 };
    let spliced = with_chain_if_here(ask.quiet, |c| splice::splice(src, ask, c, &mut HostLog));
    unsafe { content.write(u8::from(spliced.as_ref().is_some_and(|s| s.content))) };
    let text = spliced.map(|s| s.text);
    let text = if a.tokens != 0 { Some(tokens::expand(text.as_deref().unwrap_or(src), &chain::sizes())) } else { text };
    unsafe { give(text.filter(|t| t != src), out) }
}

/// The resource chain's text for `<name>.shd`, for a reader outside the splice, into `*out`. 1; 0 with nothing written
/// when the bridge is off or nothing answers. **Thread:** game.
///
/// # Safety
/// `name` valid for `len` bytes; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_chain_text(name: *const u8, len: usize, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let name = unsafe { text_in(name, len) };
    unsafe { give(name.and_then(|n| with_chain(true, |c| splice::chain_text(n, c, &mut HostLog))), out) }
}

/// A content stage's whole text, every include it names resolved and nothing substituted, into `*out`, as
/// [`cxrs_shd_chain_text`] answers. `what` names the program in the log. **Thread:** game.
///
/// # Safety
/// `name` and `what` valid for their lengths; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_content_stage(
    name: *const u8,
    len: usize,
    what: *const u8,
    what_len: usize,
    quiet: u8,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let args = unsafe { text_in(name, len) }.zip(unsafe { text_in(what, what_len) });
    let quiet = quiet != 0;
    let text = args.and_then(|(n, w)| with_chain(quiet, |c| splice::content_stage(n, w, quiet, c, &mut HostLog)));
    unsafe { give(text, out) }
}

/// Content stage `stock` (`<name>.shd`) rewritten to run whole as a function of the stage whose text ahead of it is
/// `env`, into `*out`. 1; 0 with nothing written, and a log line, for one with no `main`. **Thread:** game.
///
/// # Safety
/// The three texts valid for their lengths; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_main_text(
    stock: *const u8,
    stock_len: usize,
    name: *const u8,
    name_len: usize,
    env: *const u8,
    env_len: usize,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let (Some(stock), Some(name), Some(env)) =
        (unsafe { text_in(stock, stock_len) }, unsafe { text_in(name, name_len) }, unsafe { text_in(env, env_len) })
    else {
        return 0;
    };
    let ask = Ask { what: name, quiet: false, from_content: true, host: true };
    unsafe { give(with_chain(false, |c| splice::main_text(stock, name, ask, env, c, &mut HostLog)), out) }
}

/// The adapter between a content `inc_target.shd` and the entry points Alloy's lit stages call, chosen by `standard`,
/// the winning `inc_standard.shd` (`has_standard` 0 for none), into `*out`. 1; 0 with nothing written when `text` does not
/// define the entry point. **Thread:** any.
///
/// # Safety
/// `text` and `standard` valid for their lengths; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_target_adapter(
    text: *const u8,
    text_len: usize,
    has_standard: u8,
    standard: *const u8,
    standard_len: usize,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    let args = unsafe { text_in(text, text_len) }.zip(unsafe { text_in(standard, standard_len) });
    let adapter = args.and_then(|(t, s)| splice::target_adapter(t, (has_standard != 0).then_some(s)));
    unsafe { give(adapter.map(String::from), out) }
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

    const LEAF: &str = "new";

    /// Answers `cx_leaf` with [`LEAF`], and nothing else.
    unsafe extern "C" fn leaf(ctx: usize, name: *const u8, len: usize, reply: *mut Reply) {
        assert_eq!(ctx, 7);
        if unsafe { text_in(name, len) } == Some("cx_leaf") {
            assert_eq!(unsafe { cxrs_shd_reply(reply, LEAF.as_ptr(), LEAF.len()) }, 1);
        }
    }

    #[test]
    fn a_library_is_swapped_through_the_callback() {
        const SRC: &str = "a\n//@cx-lib cx_leaf\nold\n//@cx-end cx_leaf\nb";
        let mut out = P16GlslBuf::default();
        assert_eq!(unsafe { cxrs_shd_content(SRC.as_ptr(), SRC.len(), Some(leaf), 7, &mut out) }, 1);
        assert_eq!(take(out), SRC.replace("old", LEAF));
        let other = SRC.replace("cx_leaf", "cx_other");
        let mut out = P16GlslBuf::default();
        assert_eq!(unsafe { cxrs_shd_content(other.as_ptr(), other.len(), Some(leaf), 7, &mut out) }, 0);
        assert!(out.ptr.is_null());
    }

    #[test]
    fn embedded_texts_and_names_cross() {
        let mut out = P16GlslBuf::default();
        let n = unsafe { cxrs_shd_names(&mut out) };
        let names = take(out);
        assert_eq!(names.lines().count(), n);
        assert!(names.lines().any(|l| l == "cx_cast_fs.glsl"));
        let name = "cx_cast_fs.glsl";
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
            assert_eq!(cxrs_shd_reply(&mut Reply::default(), null, 1), 0);
            assert_eq!(cxrs_shd_set_source(None, None), 0);
            assert_eq!(cxrs_shd_sizes(core::ptr::null()), 0);
            assert_eq!(cxrs_shd_finish(core::ptr::null(), &mut out, &mut 0), 0);
            assert_eq!(cxrs_shd_tokens(null, 1, &mut out), 0);
            assert_eq!(cxrs_shd_chain_text(null, 1, &mut out), 0);
            assert_eq!(cxrs_shd_content_stage(null, 1, null, 0, 1, &mut out), 0);
            assert_eq!(cxrs_shd_main_text(null, 1, null, 0, null, 0, &mut out), 0);
            assert_eq!(cxrs_shd_target_adapter(null, 1, 0, null, 0, &mut out), 0);
            assert_eq!(cxrs_shd_override(null, 1, 1, &mut out), 0);
            assert_eq!(cxrs_shd_swap(null, 1, 1, &mut out), 0);
            assert_eq!(cxrs_shd_lib(null, 1, null, 0, 1, &mut out), 0);
            assert_eq!(cxrs_shd_blocks_safe(null, 1, null, 0), 0);
            assert_eq!(cxrs_shd_pass_safe(null, 1), 0);
            assert_eq!(cxrs_shd_pair(core::ptr::null(), &mut out, &mut P16GlslBuf::default()), 0);
            assert_eq!(cxrs_shd_embedded(null, 4, 1, &mut out), 0);
            assert_eq!(cxrs_shd_embedded(null, 4, 1, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_shd_names(core::ptr::null_mut()), 0);
            assert_eq!(cxrs_shd_expand(null, 1, null, 0, &mut out), 0);
            assert_eq!(cxrs_shd_content(null, 0, None, 0, &mut out), 0);
        }
        assert!(out.ptr.is_null());
    }

    /// The one test here that registers a reader, which is for the process.
    #[test]
    fn a_pair_comes_through_the_reader() {
        const OVER: &str = "#version 460 core\nvoid main() { }\n";
        unsafe extern "C" fn region(_: *const chain::RegionIn, _: *mut Reply) {}
        unsafe extern "C" fn read(kind: u32, name: *const u8, len: usize, _: u8, reply: *mut Reply, _: *mut i64) -> u32 {
            if kind == chain::KIND_SHD && unsafe { text_in(name, len) } == Some("cx_f") {
                assert_eq!(unsafe { cxrs_shd_reply(reply, OVER.as_ptr(), OVER.len()) }, 1);
            }
            0
        }
        assert_eq!(cxrs_shd_set_source(Some(read), Some(region)), 1);
        assert_eq!(cxrs_shd_set_source(Some(read), Some(region)), 0);
        cxrs_shd_edge();
        let t = |s: &'static str| Text { ptr: s.as_ptr(), len: s.len() };
        let args = PairIn {
            vs_ref: t("cx_v"),
            vs: t("void main() {}"),
            fs_ref: t("cx_f"),
            fs: t("old"),
            what: t("test"),
            quiet: 1,
            check: 0,
        };
        let (mut vs, mut fs) = (P16GlslBuf::default(), P16GlslBuf::default());
        assert_eq!(unsafe { cxrs_shd_pair(&args, &mut vs, &mut fs) }, PAIR_FS | PAIR_STAGED);
        assert!(vs.ptr.is_null());
        assert_eq!(take(fs), OVER);
        let mut out = P16GlslBuf::default();
        assert_eq!(unsafe { cxrs_shd_override(b"cx_f".as_ptr(), 4, 1, &mut out) }, 1);
        assert_eq!(take(out), OVER);
        assert_eq!(unsafe { cxrs_shd_pair(&args, &mut vs, &mut vs) }, 0);
    }
}
