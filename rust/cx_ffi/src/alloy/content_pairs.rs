//! The C ABI of a server's hosted stages (`cx_alloy::programs::content`): a content pair is read into a handle
//! ([`cxrs_prog_content_read`]), whose programs are compiled off the game's thread and taken with
//! [`cxrs_prog_content_poll`]; a sky pair is built at once ([`cxrs_prog_sky`]), or as a set ([`super::stage_set`]).
//!
//! **Thread:** the game's, every call.

use alloc::vec::Vec;

use cx_alloy::programs::build::Shaderc;
use cx_alloy::programs::content::{self, Polled};
use cx_core::alloy::shader::content::Half;
use cx_core::alloy::shader::pairs::{self, Names, NoProgram, Read, Variant};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::alloy::shader::surfaces::Surfaces;
use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_vk::Device;

use super::content_stage::{pack, push_params};
use super::pass::{dev_in, out_ok};
use super::program::{GET_SCALAR_BLOCKS, ProgGot};
use super::shader::{Text, text_in};
use crate::graphics::vk_glsl::{P16GlslBuf, pack_program, vec_to_buf};

/// A pair's halves, each by the name it runs under.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PairNames {
    pub vs: Text,
    pub fs: Text,
    /// `PAIR_*`.
    pub flags: u32,
    /// What the shim numbers a content pair.
    pub feat: u32,
}

/// The vertex half is a native stage.
pub const PAIR_NATIVE_VS: u32 = 1;
/// The fragment half is.
pub const PAIR_NATIVE_FS: u32 = 2;
/// Its regions keep their stubs: the self-checks' alone.
pub const PAIR_NO_HOST: u32 = 4;
/// It is a sky that covers the view, over no dome's mesh.
pub const PAIR_COVER: u32 = 8;

/// The names at `p`.
///
/// # Safety
/// `p` readable, and each text valid for its length while the answer is used.
pub(super) unsafe fn names<'a>(p: *const PairNames) -> Option<(Names<'a>, u32, u32)> {
    if !out_ok(p.cast_mut()) {
        return None;
    }
    let n = unsafe { *p };
    let (vs, fs) = unsafe { (text_in(n.vs.ptr, n.vs.len)?, text_in(n.fs.ptr, n.fs.len)?) };
    let native = (n.flags & PAIR_NATIVE_VS != 0, n.flags & PAIR_NATIVE_FS != 0);
    Some((Names { vs, fs, native, cover: n.flags & PAIR_COVER != 0 }, n.flags, n.feat))
}

/// The pair is held and runs.
pub const READ_PAIR: u32 = 1;
/// It adds nothing to the stock pair.
pub const READ_PLAIN: u32 = 2;
/// It cannot run.
pub const READ_REFUSED: u32 = 3;

/// [`ReadOut::says`]: its vertex half is one of its own, packed first.
pub const SAYS_VERTEX: u32 = 1;
/// [`ReadOut::says`]: its fragment half is one of its own, packed last.
pub const SAYS_FRAGMENT: u32 = 2;
/// [`ReadOut::says`]: the lit stage it is in can fill the G-buffer.
pub const SAYS_DEFERRED: u32 = 4;

/// What a pair is; the buffers are the caller's to free.
#[repr(C)]
#[derive(Default)]
pub struct ReadOut {
    /// The pair, the caller's to free with [`cxrs_prog_content_drop`].
    pub pair: u64,
    /// The halves of its own, each as `cxrs_shd_translate` packs one, without their text; or why it is refused.
    pub vertex: P16GlslBuf,
    pub fragment: P16GlslBuf,
    /// `SAYS_*`.
    pub says: u32,
}

/// Reads a content pair from the resource chain into the lit stages. `READ_*`, and what it is into `*out`; 0 with nothing
/// written for a bad argument. **Thread:** game.
///
/// # Safety
/// `args` readable with texts valid for their lengths; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_content_read(args: *const PairNames, out: *mut ReadOut) -> u32 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(ReadOut::default()) };
    let Some((n, flags, feat)) = (unsafe { names(args) }) else { return 0 };
    let (id, read) = content::read(feat, n, flags & PAIR_NO_HOST == 0);
    let half = |h: &Option<Half>| h.as_ref().map_or(P16GlslBuf::default(), |h| vec_to_buf(pack(h)));
    let (made, code) = match read {
        Ok(p) => {
            let says = [p.vertex.is_some(), p.fragment.is_some(), p.deferred];
            let says = says.iter().enumerate().fold(0, |all, (at, &on)| all | u32::from(on) << at);
            (ReadOut { pair: id, vertex: half(&p.vertex), fragment: half(&p.fragment), says }, READ_PAIR)
        }
        Err(Read::Refused(why)) => {
            (ReadOut { vertex: vec_to_buf(why.into_bytes()), ..ReadOut::default() }, READ_REFUSED)
        }
        Err(_) => (ReadOut::default(), READ_PLAIN),
    };
    unsafe { out.write(made) };
    code
}

/// Drops pair `pair` with all that was compiled of it. **Thread:** game.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_prog_content_drop(pair: u64) {
    content::release(pair);
}

/// Drops all that was compiled of every pair, and what is on its way. **Thread:** game.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_prog_content_clear() {
    content::clear();
}

/// [`PollIn::flags`], beside [`GET_SCALAR_BLOCKS`]: do not queue a program nobody has asked for.
pub const POLL_PEEK: u32 = 2;

/// One program of a pair.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PollIn {
    pub pair: u64,
    /// The images its native halves declare, as `cxrs_prog_slot_load` takes a hosted stage's.
    pub images: Text,
    /// `Variant`.
    pub variant: u32,
    /// `POLL_*`.
    pub flags: u32,
}

impl PollIn {
    const fn device(&self) -> DeviceOpts {
        DeviceOpts { scalar_blocks: self.flags & GET_SCALAR_BLOCKS != 0 }
    }
}

/// Nobody has asked for the program, or there is no such pair or cut.
pub const POLL_UNASKED: u32 = 0;
pub const POLL_WAITING: u32 = 1;
/// It is there; the handle names it where a device was given.
pub const POLL_READY: u32 = 2;
/// There is none; the text says why, but where the device has said it.
pub const POLL_REFUSED: u32 = 3;
/// There is none, since the images of its native halves cannot be bound.
pub const POLL_REFUSED_UNITS: u32 = 4;
/// A set's alone ([`super::stage_set`]): as waiting, but the device refused what is missing, and tries it again later.
pub const POLL_LATER: u32 = 5;

/// What a poll found; the buffer is the caller's to free.
#[repr(C)]
#[derive(Default)]
pub struct PollOut {
    /// The program, the caller's to free with `cxrs_prog_free`.
    pub handle: u64,
    pub why: P16GlslBuf,
}

/// `p` as `POLL_*`, and what it holds into `out`.
pub(super) fn answer(p: Polled, out: &mut PollOut) -> u32 {
    match p {
        Polled::Unasked => POLL_UNASKED,
        Polled::Waiting => POLL_WAITING,
        Polled::Ready(handle) => {
            out.handle = handle;
            POLL_READY
        }
        Polled::Refused(r) => {
            out.why = vec_to_buf(r.why.into_bytes());
            if r.units { POLL_REFUSED_UNITS } else { POLL_REFUSED }
        }
    }
}

/// Asks for one of a pair's programs, which a worker then compiles: `POLL_*`, and the program or why there is none into
/// `*out`. Without a device it says how far the program is, and makes none. **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `args` readable, its text valid for its length; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_content_poll(dev: *const Device, args: *const PollIn, out: *mut PollOut) -> u32 {
    if !out_ok(out) {
        return POLL_UNASKED;
    }
    unsafe { out.write(PollOut::default()) };
    if !out_ok(args.cast_mut()) {
        return POLL_UNASKED;
    }
    let a = unsafe { *args };
    let Some(images) = (unsafe { text_in(a.images.ptr, a.images.len) }) else { return POLL_UNASKED };
    let Some(v) = Variant::of(a.variant) else { return POLL_UNASKED };
    let p = content::poll(unsafe { dev_in(dev) }, a.pair, v, images, a.device(), a.flags & POLL_PEEK != 0);
    answer(p, unsafe { &mut *out })
}

fn give_program(t: Result<GlslProgramOut, NoProgram>, out: *mut P16GlslBuf) {
    let t = t.unwrap_or_else(|NoProgram(why)| GlslProgramOut { error: Some(why), ..GlslProgramOut::default() });
    // SAFETY: every caller has checked `out`
    unsafe { out.write(vec_to_buf(pack_program(&t))) };
}

/// The Vulkan text a poll of `args` compiles, packed into `*out`, for the self-checks. 1; 0 with nothing written for no such
/// pair. **Thread:** game.
///
/// # Safety
/// As [`cxrs_prog_content_poll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_content_text(args: *const PollIn, out: *mut P16GlslBuf) -> u8 {
    if !out_ok(out) || !out_ok(args.cast_mut()) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let a = unsafe { *args };
    let Some(images) = (unsafe { text_in(a.images.ptr, a.images.len) }) else { return 0 };
    let (Some(v), Some(p)) = (Variant::of(a.variant), content::texts(a.pair)) else { return 0 };
    give_program(pairs::translate(&p.vs, &p.fs, v, Surfaces::Any, images, a.device()), out);
    1
}

/// How a sky was built; the buffers are the caller's to free.
#[repr(C)]
#[derive(Default)]
pub struct SkyOut {
    pub got: ProgGot,
    /// The `.mtr` parameters its uniforms carry: a count, then each one's name, kind and lane.
    pub params: P16GlslBuf,
}

/// Builds sky pair `args` on `dev`, an empty half the stock one, `images` those its native halves declare, into `*out`. 1; 0
/// when there is no such sky: a half is not in the resource chain, said. With no `out` it only asks whether there is.
/// **Thread:** game.
///
/// # Safety
/// `dev` as [`dev_in`]; `args` readable, its texts and `images` valid for their lengths; `out` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_sky(
    dev: *const Device,
    args: *const PairNames,
    images: Text,
    flags: u32,
    out: *mut SkyOut,
) -> u8 {
    let Some((n, ..)) = (unsafe { names(args) }) else { return 0 };
    if out.is_null() {
        return u8::from(content::sky_there(n));
    }
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(SkyOut::default()) };
    let (Some(images), Some(dev)) = (unsafe { (text_in(images.ptr, images.len), dev_in(dev)) }) else { return 0 };
    let device = DeviceOpts { scalar_blocks: flags & GET_SCALAR_BLOCKS != 0 };
    let Some((got, params)) = content::sky(dev, n, images, device, &Shaderc) else { return 0 };
    let mut packed = Vec::new();
    push_params(&mut packed, &params);
    unsafe { out.write(SkyOut { got: got.into(), params: vec_to_buf(packed) }) };
    1
}

/// The Vulkan text [`cxrs_prog_sky`] compiles, packed into `*out`, for the self-checks. 1; 0 with nothing written when there
/// is no such sky. **Thread:** game.
///
/// # Safety
/// As [`cxrs_prog_sky`]; `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prog_sky_text(
    args: *const PairNames,
    images: Text,
    flags: u32,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let (Some((n, ..)), Some(images)) = (unsafe { (names(args), text_in(images.ptr, images.len)) }) else { return 0 };
    let Some(s) = content::sky_text(n) else { return 0 };
    let device = DeviceOpts { scalar_blocks: flags & GET_SCALAR_BLOCKS != 0 };
    give_program(pairs::sky_translate(&s, images, device), out);
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Text = Text { ptr: core::ptr::null(), len: 0 };
    const BAD: Text = Text { ptr: core::ptr::null(), len: 1 };

    fn text(s: &'static str) -> Text {
        Text { ptr: s.as_ptr(), len: s.len() }
    }

    #[test]
    fn bad_arguments_are_refused() {
        let (dev, null) = (core::ptr::null(), core::ptr::null_mut());
        let mut read = ReadOut { pair: 7, ..ReadOut::default() };
        let names = |vs| PairNames { vs, fs: NONE, flags: 0, feat: 0 };
        let poll = |variant, images| PollIn { pair: 9999, images, variant, flags: 0 };
        let (mut polled, mut packed, mut sky) = (PollOut::default(), P16GlslBuf::default(), SkyOut::default());
        unsafe {
            assert_eq!(cxrs_prog_content_read(core::ptr::null(), &mut read), 0);
            assert_eq!(cxrs_prog_content_read(&names(BAD), &mut read), 0);
            assert_eq!(cxrs_prog_content_read(&names(NONE), core::ptr::null_mut()), 0);
            assert_eq!(read.pair, 0);
            for args in [poll(0, NONE), poll(5, NONE), poll(0, BAD)] {
                assert_eq!(cxrs_prog_content_poll(dev, &args, &mut polled), POLL_UNASKED);
                assert_eq!(cxrs_prog_content_text(&args, &mut packed), 0);
            }
            assert_eq!(cxrs_prog_content_poll(dev, core::ptr::null(), &mut polled), POLL_UNASKED);
            assert_eq!(cxrs_prog_content_poll(dev, &poll(0, NONE), core::ptr::null_mut()), POLL_UNASKED);
            assert_eq!(cxrs_prog_content_text(core::ptr::null(), &mut packed), 0);
            assert_eq!(cxrs_prog_content_text(&poll(0, NONE), null), 0);
            assert_eq!(cxrs_prog_sky(dev, core::ptr::null(), NONE, 0, &mut sky), 0);
            assert_eq!(cxrs_prog_sky(dev, &names(NONE), NONE, 0, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_prog_sky(dev, &names(text("s")), BAD, 0, &mut sky), 0);
            assert_eq!(cxrs_prog_sky_text(core::ptr::null(), NONE, 0, &mut packed), 0);
            assert_eq!(cxrs_prog_sky_text(&names(NONE), NONE, 0, &mut packed), 0);
            assert_eq!(cxrs_prog_sky_text(&names(NONE), NONE, 0, null), 0);
        }
        cxrs_prog_content_drop(9999);
        cxrs_prog_content_clear();
        assert!(packed.ptr.is_null() && sky.got.handle == 0 && polled.handle == 0);
    }
}
