//! The registry's decode over the C ABI: a file's bytes and what is asked of them in, a picture out.

use cx_core::formats::{dds::DdsInfo, plt::PltHeader, tga::TgaInfo};
use cx_core::graphics::tex_decode::{self, Ask, Decoded, Line, Picture, Pixels};

use crate::{bytes_from_raw, bytes_from_raw_mut};

const PLT: u32 = 1;
const TGA: u32 = 1 << 1;
const PREVIEW: u32 = 1 << 2;
const CUTS: u32 = 1 << 3;
const ENV_MAP: u32 = 1 << 4;
const DATA: u32 = 1 << 5;
const PUNCHTHROUGH: u32 = 1 << 6;
const MIP: u32 = 1 << 7;
const NEAREST: u32 = 1 << 8;
const URGENT: u32 = 1 << 9;
const RIPPLE: u32 = 1 << 10;
const ENCODE: u32 = 1 << 11;
const OWN_TGA: u32 = 1 << 12;
const CUT: u32 = 1 << 13;

const COMPRESSED: u32 = 1;
const GEN_MIPS: u32 = 1 << 1;
const CHAINED: u32 = 1 << 2;
const TAIL: u32 = 1 << 3;
const OWN: u32 = 1 << 4;
const MEAN: u32 = 1 << 5;
const OVER_LAYERS: u32 = 1 << 6;
const STRAY_PIXELS: u32 = 1 << 7;
const SCARCE: u32 = 1 << 8;

/// [`Ask`] as C# lays it out.
#[repr(C)]
pub struct TexAskPod {
    pub resref: *const u8,
    pub resref_len: u32,
    pub flags: u32,
    pub grid_x: i32,
    pub grid_y: i32,
}

/// [`Decoded`] as C# reads it. `px` is the caller's, who gives it back to [`cxrs_tex_free`] with `px_len`; null for a file that
/// was refused, which `why` then names.
#[repr(C)]
pub struct TexPicturePod {
    pub px: *mut u8,
    pub px_len: u64,
    pub bytes: i64,
    pub w: i32,
    pub h: i32,
    pub levels: i32,
    pub channels: i32,
    pub gl_fmt: u32,
    pub full_w: i32,
    pub flags: u32,
    pub mean: [f32; 3],
    pub plt_layers: u16,
    pub cov: u8,
    pub holes: u8,
    pub graded: u8,
    pub pad: [u8; 3],
    pub cov_why: Line,
    pub why: Line,
}

impl TexPicturePod {
    fn of(d: Decoded) -> Self {
        let p = d.picture.unwrap_or_default();
        let on = |b: bool, f: u32| if b { f } else { 0 };
        let flags = on(p.compressed, COMPRESSED)
            | on(p.gen_mips, GEN_MIPS)
            | on(p.chained, CHAINED)
            | on(p.tail, TAIL)
            | on(p.own, OWN)
            | on(p.mean.is_some(), MEAN)
            | on(d.over_layers, OVER_LAYERS)
            | on(d.stray_pixels, STRAY_PIXELS)
            | on(d.scarce, SCARCE);
        let (px, px_len) = if p.px.is_empty() { (core::ptr::null_mut(), 0) } else { Pixels::new(p.px).into_raw() };
        Self {
            px,
            px_len: px_len as u64,
            bytes: p.bytes,
            w: p.w,
            h: p.h,
            levels: p.levels,
            channels: p.channels,
            gl_fmt: p.gl_fmt,
            full_w: p.full_w,
            flags,
            mean: p.mean.unwrap_or_default(),
            plt_layers: p.plt_layers,
            cov: p.cov,
            holes: p.holes,
            graded: p.graded,
            pad: [0; 3],
            cov_why: p.cov_why,
            why: d.why,
        }
    }
}

/// Decode the `raw_len` bytes at `raw` as `ask` says. 1 with a picture in `out`, 0 with why there is none.
///
/// # Safety
/// `raw` must be readable for `raw_len` bytes, `ask` and the name it points at readable, `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_decode(raw: *const u8, raw_len: usize, ask: *const TexAskPod, out: *mut TexPicturePod) -> i32 {
    if ask.is_null() || out.is_null() {
        return 0;
    }
    let (raw, a) = unsafe { (bytes_from_raw(raw, raw_len), &*ask) };
    let on = |f: u32| a.flags & f != 0;
    let ask = Ask {
        resref: unsafe { bytes_from_raw(a.resref, a.resref_len as usize) },
        plt: on(PLT),
        tga: on(TGA),
        preview: on(PREVIEW),
        cuts: on(CUTS),
        env_map: on(ENV_MAP),
        data: on(DATA),
        punchthrough: on(PUNCHTHROUGH),
        mip: on(MIP),
        nearest: on(NEAREST),
        urgent: on(URGENT),
        ripple: on(RIPPLE),
        cut: on(CUT),
        grid_x: a.grid_x,
        grid_y: a.grid_y,
        encode: on(ENCODE),
        own_tga: on(OWN_TGA),
    };
    let pod = TexPicturePod::of(tex_decode::decode(raw, &ask));
    let made = i32::from(!pod.px.is_null());
    unsafe { out.write(pod) };
    made
}

/// The preview out of a window of a DDS that starts `origin` bytes into the file `info` was parsed from. 0, and nothing in
/// `out`, when the window does not hold one.
///
/// # Safety
/// `raw` must be readable for `raw_len` bytes, `info` readable, `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_preview(
    raw: *const u8,
    raw_len: usize,
    info: *const DdsInfo,
    origin: u64,
    out: *mut TexPicturePod,
) -> i32 {
    if info.is_null() || out.is_null() {
        return 0;
    }
    let Ok(Some(p)) = tex_decode::tail(unsafe { bytes_from_raw(raw, raw_len) }, unsafe { &*info }, origin) else { return 0 };
    let picture: Option<Picture> = Some(p);
    unsafe { out.write(TexPicturePod::of(Decoded { picture, ..Decoded::default() })) };
    1
}

/// Give back the bytes of a picture. Null is nothing.
///
/// # Safety
/// `px` and `len` must be what one decode answered, given back once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_free(px: *mut u8, len: u64) {
    if !px.is_null() {
        // SAFETY: the caller's.
        drop(unsafe { Pixels::from_raw(px, len as usize) });
    }
}

/// How many pictures one of the calls above gave out and nobody gave back.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_pictures_out() -> i32 {
    tex_decode::pixels_out()
}

/// The chain of `info`'s file into `dst`, its missing levels made or padded. 0 when there was no memory to make them with.
///
/// # Safety
/// `raw` must be readable for `raw_len` bytes, `info` readable, `dst` writable for `dst_len` bytes and apart from both.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dds_copy_chain(raw: *const u8, raw_len: usize, info: *const DdsInfo, dst: *mut u8, dst_len: usize) -> i32 {
    if info.is_null() {
        return 0;
    }
    let (raw, dst) = unsafe { (bytes_from_raw(raw, raw_len), bytes_from_raw_mut(dst, dst_len)) };
    i32::from(tex_decode::pad_chain(raw, unsafe { &*info }, dst).is_ok())
}

/// Why a DDS header is refused, as text.
///
/// # Safety
/// `info` must be readable and `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dds_why(info: *const DdsInfo, out: *mut Line) {
    unsafe { out.write(tex_decode::dds_why(&*info)) }
}

/// Why a TGA is refused, as text.
///
/// # Safety
/// `info` must be readable and `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tga_why(info: *const TgaInfo, out: *mut Line) {
    unsafe { out.write(tex_decode::tga_why(&*info)) }
}

/// Why a PLT header is refused, as text.
///
/// # Safety
/// `info` must be readable and `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_why(info: *const PltHeader, out: *mut Line) {
    unsafe { out.write(tex_decode::plt_why(&*info)) }
}

/// Why a PLT's run-length stream is refused, as text.
///
/// # Safety
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plt_unrle_why(err: u8, a: i64, b: i64, out: *mut Line) {
    unsafe { out.write(tex_decode::unrle_why(err, a, b)) }
}

/// For a check: the box-mean chain of `level0` into `dst`, which holds it exactly. 0 when it does not, or for a picture that takes none.
///
/// # Safety
/// `level0` must be readable for `len` bytes and `dst` writable for `dst_len`, apart from each other.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mip_box_chain(level0: *const u8, len: usize, w: i32, h: i32, channels: i32, dst: *mut u8, dst_len: usize) -> i32 {
    let (top, dst) = unsafe { (bytes_from_raw(level0, len), bytes_from_raw_mut(dst, dst_len)) };
    match tex_decode::boxed_levels(top, w, h, channels) {
        Ok(Some(c)) if c.len() == dst.len() => {
            dst.copy_from_slice(&c);
            1
        }
        _ => 0,
    }
}
