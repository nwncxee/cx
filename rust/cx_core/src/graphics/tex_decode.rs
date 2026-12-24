//! A texture file as the bytes a worker read, turned into the levels that go up: which container it is read as, what its alpha
//! means for a draw, which mips it keeps and whether it is stored as blocks. Pure: no lock, no file, no device. The bytes come
//! from a server's hak as often as from the game, so nothing here trusts a header, and memory that cannot be had refuses the
//! picture instead of ending the process.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicI32, Ordering};

use crate::alloy::assets::model_load::raster_prepare_tga_eligible;
use crate::alloy::assets::types::{RASTER_PREP_BAD_PX, RASTER_PREP_BEYOND_NOT_OWNED, RASTER_PREP_NOT_PIXELS, RASTER_PREP_OK};
use crate::alloy::tex_owned::load_decode::dds_prepare_alloc_size;
use crate::formats::dds::{self, CopyState, DdsFmt, DdsInfo};
use crate::formats::{bcn, plt, tga};
use crate::graphics::{mip_chain, tex_coverage};

/// The preview's largest side: the first mip at or under it, and the levels below.
pub const PREVIEW_SIDE: i32 = 64;
/// The largest side of a normal, specular, roughness, height or occlusion map whose file carries mips below level 0.
pub const COMPANION_MAX_SIDE: i32 = 1024;
/// The smallest side of a TGA that is worth storing as blocks.
pub const TGA_BCN_MIN_SIDE: i32 = 64;
/// The room before level 0 that the same file takes when the engine is handed it: the size limit counts it here too.
const DDS_PREFIX: i32 = 144;

/// The largest side a TGA's header can say.
const MAX_TGA_SIDE: i32 = u16::MAX as i32;

const GL_R8: u32 = 0x8229;
const GL_RG8: u32 = 0x822B;
const GL_RGB8: u32 = 0x8051;
const GL_RGBA8: u32 = 0x8058;

/// A line of text in the block it is handed over in; what does not fit is cut at a character's end.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct Line {
    pub len: u32,
    pub at: [u8; 252],
}

impl Default for Line {
    fn default() -> Self {
        Self { len: 0, at: [0; 252] }
    }
}

impl Line {
    pub fn of(args: fmt::Arguments) -> Self {
        let mut l = Self::default();
        let _ = l.write_fmt(args);
        l
    }

    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.at[..(self.len as usize).min(self.at.len())]).unwrap_or("")
    }
}

impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let from = self.len as usize;
        let mut n = s.len().min(self.at.len() - from);
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        self.at[from..from + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n as u32;
        Ok(())
    }
}

macro_rules! line {
    ($($a:tt)*) => { Line::of(format_args!($($a)*)) };
}

/// What a decode is asked for beside the file's bytes.
#[derive(Copy, Clone, Debug, Default)]
pub struct Ask<'a> {
    pub resref: &'a [u8],
    /// The slot wants the PLT's two channels.
    pub plt: bool,
    /// The file is a TGA; a DDS otherwise.
    pub tga: bool,
    /// A preview will do, where the file has mips for one.
    pub preview: bool,
    /// The texture cuts a surface.
    pub cuts: bool,
    pub env_map: bool,
    /// Its `.txi` says the bytes are values, not colour.
    pub data: bool,
    pub punchthrough: bool,
    pub mip: bool,
    pub nearest: bool,
    pub urgent: bool,
    /// A rippling texture stays the image it is: the ripple writes level 0 anew.
    pub ripple: bool,
    /// A sheet goes up as its first cell. One whose slot does not know its kind yet stays whole.
    pub cut: bool,
    pub grid_x: i32,
    pub grid_y: i32,
    /// TGAs may be stored as blocks.
    pub encode: bool,
    /// The TGA kinds the engine's reader gets wrong are ours to read.
    pub own_tga: bool,
}

impl Ask<'_> {
    fn cells(&self) -> i32 {
        self.grid_x.wrapping_mul(self.grid_y)
    }

    fn ends(&self, tail: &[u8]) -> bool {
        self.resref.len() >= tail.len() && self.resref[self.resref.len() - tail.len()..].eq_ignore_ascii_case(tail)
    }

    fn companion(&self, fmt: u8) -> bool {
        self.data
            || (fmt >= DdsFmt::Bc4 as u8 && fmt <= DdsFmt::Bc5S as u8)
            || [&b"_n"[..], b"_s", b"_r", b"_h", b"_ao"].iter().any(|t| self.ends(t))
    }
}

/// Pictures given out and not back yet.
static OUT: AtomicI32 = AtomicI32::new(0);

/// How many [`Pixels`] there are.
pub fn pixels_out() -> i32 {
    OUT.load(Ordering::Relaxed)
}

/// A picture's bytes on their way from the decode to the upload, counted for as long as somebody has them.
pub struct Pixels(Box<[u8]>);

impl Pixels {
    pub fn new(px: Vec<u8>) -> Self {
        OUT.fetch_add(1, Ordering::Relaxed);
        Self(px.into_boxed_slice())
    }

    /// Lets the caller own them by their address and length.
    pub fn into_raw(self) -> (*mut u8, usize) {
        let mut own = core::mem::ManuallyDrop::new(self);
        let len = own.0.len();
        (Box::into_raw(core::mem::take(&mut own.0)).cast(), len)
    }

    /// # Safety
    /// Both came from one [`Pixels::into_raw`], and nobody else owns them.
    pub unsafe fn from_raw(at: *mut u8, len: usize) -> Self {
        // SAFETY: the caller's.
        Self(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(at, len)) })
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        OUT.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A decoded texture: `px` holds `levels` of it from level 0 down, or the whole sheet its cell is cut from.
#[derive(Default)]
pub struct Picture {
    pub px: Vec<u8>,
    pub w: i32,
    pub h: i32,
    pub levels: i32,
    pub channels: i32,
    pub gl_fmt: u32,
    /// What goes up; less than `px` for a cell of a sheet.
    pub bytes: i64,
    pub compressed: bool,
    /// The device is to make the levels under the first.
    pub gen_mips: bool,
    /// `px` is a whole chain of texels.
    pub chained: bool,
    /// `px` is a preview.
    pub tail: bool,
    /// The blocks were made or cut here, not stored so.
    pub own: bool,
    pub cov: u8,
    pub holes: u8,
    pub graded: u8,
    pub plt_layers: u16,
    pub mean: Option<[f32; 3]>,
    /// The sheet's width, for a cell cut from one.
    pub full_w: i32,
    /// Which decode answered the coverage.
    pub cov_why: Line,
}

/// What a file came to, with what a PLT said on the way even when it was refused after.
#[derive(Default)]
pub struct Decoded {
    pub picture: Option<Picture>,
    /// Why there is none.
    pub why: Line,
    /// ... for want of memory alone: the same file may do a while later.
    pub scarce: bool,
    /// The PLT declares more layers than an instance carries.
    pub over_layers: bool,
    /// ... and a pixel names one.
    pub stray_pixels: bool,
}

type Read<T> = Result<T, Line>;

/// The runtime's words for memory that is not there, which the log has always used.
const NO_MEMORY: &str = "OutOfMemoryException: Insufficient memory to continue the execution of the program.";

fn no_memory() -> Line {
    line!("{NO_MEMORY}")
}

/// Nothing yet, with room for `n` bytes.
fn room(n: usize) -> Read<Vec<u8>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| no_memory())?;
    Ok(v)
}

/// `n` zero bytes, and none of them touched yet when the system hands them out so.
fn zeroed(n: usize) -> Read<Vec<u8>> {
    if n == 0 {
        return Ok(Vec::new());
    }
    let layout = core::alloc::Layout::array::<u8>(n).map_err(|_| no_memory())?;
    // SAFETY: the layout is not empty, and the vector takes over exactly the block the global allocator gave for it.
    unsafe {
        let at = alloc::alloc::alloc_zeroed(layout);
        if at.is_null() {
            return Err(no_memory());
        }
        Ok(Vec::from_raw_parts(at, n, n))
    }
}

fn copied(from: &[u8]) -> Read<Vec<u8>> {
    let mut v = room(from.len())?;
    v.extend_from_slice(from);
    Ok(v)
}

const fn half(n: i32) -> i32 {
    if n >> 1 < 1 { 1 } else { n >> 1 }
}

/// Levels of a `w` by `h` image down to one texel.
pub const fn levels(w: i32, h: i32) -> i32 {
    let (mut w, mut h, mut n) = (w, h, 1);
    while w > 1 || h > 1 {
        w = half(w);
        h = half(h);
        n += 1;
    }
    n
}

/// The GL internal format a block format goes up as; 0 for none. The plain one for an sRGB file too: every other texture
/// reaches the shaders undecoded.
pub const fn gl_format(fmt: u8) -> u32 {
    match fmt {
        1 => 0x83F0,
        2 => 0x83F2,
        3 => 0x83F3,
        4 => 0x8DBB,
        5 => 0x8DBC,
        6 => 0x8DBD,
        7 => 0x8DBE,
        8 => 0x8E8F,
        9 => 0x8E8E,
        10 => 0x8E8C,
        _ => 0,
    }
}

/// A block format's name in the log.
pub const fn fmt_name(fmt: u8) -> &'static str {
    match fmt {
        1 => "Bc1",
        2 => "Bc2",
        3 => "Bc3",
        4 => "Bc4",
        5 => "Bc4S",
        6 => "Bc5",
        7 => "Bc5S",
        8 => "Bc6U",
        9 => "Bc6S",
        10 => "Bc7",
        _ => "None",
    }
}

/// Why a DDS is refused.
pub fn dds_why(i: &DdsInfo) -> Line {
    let (w, h, n, avail) = (i.w, i.h, i.err_detail, i.err_avail);
    match i.err {
        1 => line!("shorter than any header"),
        2 => line!("truncated Microsoft header"),
        3 => line!("a volume texture"),
        4 => line!("a cube map with only some faces (caps2 0x{n:x})"),
        5 => line!("truncated DX10 header"),
        6 => line!("DXGI format {n} is not a BC1-BC7 UNORM/SNORM/SRGB/UF16/SF16 one"),
        7 => line!("resource dimension {n} (2D only)"),
        8 => line!("an array of {n}: nothing in Alloy or the engine samples a texture array"),
        9 => line!("FourCC 0x{n:08x} is not DXT1/DXT3/DXT5/ATI1/ATI2/BC4U/BC4S/BC5U/BC5S/DX10"),
        10 => line!("legacy channel count {} (3 or 4 only)", i.channels),
        11 => line!("size {w}x{h}"),
        12 => line!("a cube map with {w}x{h} faces"),
        13 => line!("{avail} bytes after the header, level 0 needs {n}"),
        14 => line!("{avail} bytes after the header, six faces need {n}"),
        _ => line!("invalid DDS header"),
    }
}

/// Why a TGA is refused.
pub fn tga_why(t: &tga::TgaInfo) -> Line {
    let (px, n, avail) = (t.px, t.err_detail, t.err_avail);
    match t.err {
        1 => line!("{avail} bytes, shorter than the header"),
        2 => line!("colour map type {}, {}-bit entries, {}-bit indices", t.cmap_type, t.cmap_bits, t.pixel_bits),
        3 => line!("colour-mapped, decodes to {n} bytes"),
        4 => line!("an index outside the colour map, or the stream ends before the pixels do"),
        5 => line!("type {} at {px} byte(s)/pixel: the engine's R/B swap reaches past each pixel", t.img_type),
        6 => line!("0 bytes/pixel"),
        7 => line!("{avail} bytes, the pixels end at {n}"),
        8 => line!("RLE at {px} byte(s)/pixel"),
        9 => line!("RLE size {n} wraps the engine's 32-bit product"),
        10 => line!("RLE decodes to {n} bytes"),
        11 => line!("the RLE stream ends before the pixels do"),
        12 => line!("greyscale RLE at {px} byte(s)/pixel"),
        13 => line!("greyscale RLE decodes to {n} bytes"),
        14 => line!("image type {}", t.img_type),
        _ => line!("unrecognised TGA shape"),
    }
}

/// Why a PLT's header is refused.
pub fn plt_why(p: &plt::PltHeader) -> Line {
    let (w, h, avail) = (p.w, p.h, p.err_avail);
    match p.err {
        1 => line!("{avail} bytes, shorter than the 24-byte header"),
        2 => line!("the first dword is not 'PLT '"),
        3 => line!("{w}x{h} is outside the engine's 1..{}", plt::MAX_SIDE),
        4 => line!("{} layers, outside the engine's 1..{}", p.layers, plt::MAX_FILE_LAYERS),
        5 => line!("{avail} bytes of pairs for a {w}x{h} image, which needs {}", p.err_detail),
        _ => line!("invalid PLT header"),
    }
}

/// Why a PLT's run-length stream is refused.
pub fn unrle_why(err: u8, a: i64, b: i64) -> Line {
    match err {
        6 => line!("the RLE stream ends after {a} of {b} bytes"),
        7 => line!("the RLE stream ends on a run byte"),
        8 => line!("an RLE literal run of {a} overruns the stream"),
        _ => line!("invalid PLT RLE stream"),
    }
}

/// The coverage note: the route that answered, and what the answer means for the cutout test.
fn cov_why(cov: u8, route: fmt::Arguments) -> Line {
    match cov {
        tex_coverage::COV_OPAQUE => line!("{route} -> Opaque: the cutout test is off for it, so nothing is discarded"),
        tex_coverage::COV_UNKNOWN => line!("{route} -> Unknown: the decode could not answer, so it keeps the 0.2 cutout"),
        tex_coverage::COV_CUTOUT => line!("{route} -> Cutout"),
        _ => line!("{route} -> Blended"),
    }
}

impl Picture {
    /// The verdict on its alpha; a data texture's is given without a scan, as its alpha holds values.
    fn covered(&mut self, data: bool, stats: impl FnOnce(&[u8]) -> u32, container: fmt::Arguments, route: fmt::Arguments) {
        if data {
            (self.cov, self.holes, self.graded) = (tex_coverage::COV_OPAQUE, 0, 0);
            self.cov_why = line!("{container} marked data by its .txi -> Opaque, unscanned (its bytes go up as stored)");
            return;
        }
        let s = stats(&self.px);
        (self.cov, self.holes, self.graded) = (s as u8, (s >> 8) as u8, (s >> 16) as u8);
        self.cov_why = cov_why(self.cov, route);
    }

    fn mean_of(&mut self, s: bcn::ScanStats) {
        self.mean = (s.mean_ok != 0).then_some([s.mean_r, s.mean_g, s.mean_b]);
    }

    /// The mean colour of its blocks, for the two formats whose end points give one.
    fn mean_of_blocks(&mut self, fmt: u8) {
        if fmt == DdsFmt::Bc1 as u8 || fmt == DdsFmt::Bc3 as u8 {
            let top = level_size(self.w, self.h, self.channels).min(self.px.len());
            let s = bcn::scan_dxt(&self.px[..top], self.w as u32, self.h as u32, fmt == DdsFmt::Bc3 as u8, 0);
            self.mean_of(s);
        }
    }
}

fn level_size(w: i32, h: i32, channels: i32) -> usize {
    dds::level_size_u64(w, h, channels) as usize
}

/// The bytes a worker read, as the picture they make.
pub fn decode(raw: &[u8], ask: &Ask) -> Decoded {
    let mut out = Decoded::default();
    let made = if ask.plt { plt_picture(raw, &mut out) } else if ask.tga { tga_picture(raw, ask) } else { dds_picture(raw, ask) };
    match made {
        Ok(p) => out.picture = Some(p),
        Err(why) => out.refuse(why),
    }
    out
}

impl Decoded {
    fn refuse(&mut self, why: Line) {
        self.scarce = why.text() == NO_MEMORY;
        self.why = why;
    }
}

// ---- PLT ----

fn plt_picture(raw: &[u8], out: &mut Decoded) -> Read<Picture> {
    let head = plt::parse_plt(raw);
    if head.err != plt::ERR_OK {
        return Err(plt_why(&head));
    }
    out.over_layers = head.layers > plt::LAYERS as i32;
    let n = levels(head.w, head.h);
    let bytes = plt::chain_bytes(head.w, head.h, n);
    let want = head.w as i64 * head.h as i64 * plt::BYTES_PER_PIXEL as i64;
    if bytes <= 0 || want <= 0 || want > bytes {
        return Err(line!("invalid PLT mip chain dimensions"));
    }
    let (bytes, want) = (bytes as usize, want as usize);
    let body = raw.get(plt::HEADER_BYTES..).unwrap_or(&[]);
    let mut px;
    if head.rle != 0 {
        // Read through once first, so that a lying header is refused before the whole chain is taken.
        rle_covers(body, want as i64)?;
        px = zeroed(bytes)?;
        plt::unrle(body, &mut px[..want]).map_err(|(e, a, b)| unrle_why(e as u8, a, b))?;
    } else {
        px = room(bytes)?;
        px.extend_from_slice(body.get(..want).ok_or_else(|| line!("invalid PLT header"))?);
        px.resize(bytes, 0);
    }
    let (mask, top) = plt::layer_mask_and_max(&px[..want]);
    out.stray_pixels = top as usize >= plt::LAYERS;
    if !plt::build_mips(&mut px, head.w, head.h, n) {
        return Err(line!("PLT mip chain build failed"));
    }
    // A PLT carries no alpha of its own: the composite's is the palette texel's, and that channel is the engine's
    // reflectivity mask, not coverage. The shipped palettes ramp it down as the intensity rises, so read as coverage it would
    // punch a third of an armour away. Every PLT-wearing appearance names an environment map, which makes the engine's
    // `Material::GetIsOpaque` answer opaque without asking the texture. A gob the game gives no environment map is asked
    // whether the texture has alpha, which a PLT always answers yes; that is per instance, so it is not this verdict's.
    Ok(Picture {
        px,
        w: head.w,
        h: head.h,
        levels: n,
        gl_fmt: GL_RG8,
        bytes: bytes as i64,
        plt_layers: mask as u16,
        cov: tex_coverage::COV_OPAQUE,
        cov_why: line!(
            "PLT -> Opaque where its gob is env-mapped (palette alpha = reflectivity); a cutout on the palette alpha where it is \
             not, blended where it wears a graded colour"
        ),
        ..Picture::default()
    })
}

/// Does the stream make `want` bytes? Reads it and writes nothing.
fn rle_covers(src: &[u8], want: i64) -> Read<()> {
    let (mut at, mut made) = (0usize, 0i64);
    while made < want {
        let Some(&ctl) = src.get(at) else { return Err(unrle_why(6, made, want)) };
        at += 1;
        let count = ((ctl & 0x7f) as i64 + 1).min(want - made);
        let takes = if ctl & 0x80 != 0 { 1 } else { count as usize };
        if takes > src.len() - at {
            return Err(if ctl & 0x80 != 0 { unrle_why(7, made, want) } else { unrle_why(8, count, want) });
        }
        at += takes;
        made += count;
    }
    Ok(())
}

// ---- TGA ----

fn tga_picture(raw: &[u8], ask: &Ask) -> Read<Picture> {
    let t = tga::parse_tga(raw);
    let beyond = t.cmap != 0 || t.img_type == 11;
    match raster_prepare_tga_eligible(t.verdict, beyond, ask.own_tga, t.px, t.w, t.h) {
        RASTER_PREP_OK => {}
        RASTER_PREP_NOT_PIXELS => return Err(tga_why(&t)),
        RASTER_PREP_BEYOND_NOT_OWNED => return Err(line!("decoded differently by the engine while it owns TGA decoding")),
        RASTER_PREP_BAD_PX => return Err(line!("{} bytes/pixel", t.px)),
        _ => return Err(line!("{}x{}: no pixels or size overflow", t.w, t.h)),
    }
    // Fits: the check above bounds the product.
    let bytes = t.w as usize * t.h as usize * t.px as usize;
    let mut px = zeroed(bytes)?;
    if !tga::decode_tga(raw, &t, &mut px) {
        return Err(line!("cxrs_tga_decode failed"));
    }
    let mut p = Picture {
        px,
        w: t.w,
        h: t.h,
        levels: levels(t.w, t.h),
        channels: t.px,
        gl_fmt: match t.px {
            1 => GL_R8,
            3 => GL_RGB8,
            _ => GL_RGBA8,
        },
        bytes: bytes as i64,
        gen_mips: true,
        ..Picture::default()
    };
    let (w, h, n) = (t.w as u32, t.h as u32, t.px);
    p.covered(
        ask.data,
        |px| if n < 4 { tex_coverage::COV_OPAQUE as u32 } else { tex_coverage::of_raster_stats(px, w, h, n as u32) },
        format_args!("TGA"),
        format_args!("TGA, {n} channel(s)"),
    );
    let stats = bcn::scan_raw(&p.px, w as usize * n as usize, n as u32, 0, 0, w, h, 0);
    p.mean_of(stats);
    if ask.cuts && !ask.env_map && !ask.data && n == 4 && ask.cells() <= 1 {
        cutout_chain(&mut p, ask.punchthrough)?;
    }
    cut_grid(&mut p, ask);
    if !p.chained && p.full_w == 0 && p.channels == 3 {
        widen(&mut p)?;
    }
    let ripples = ask.ripple && p.full_w == 0 && p.w & (p.w - 1) == 0 && p.h & (p.h - 1) == 0;
    if !p.chained && ask.mip && p.levels > 1 && p.full_w == 0 && !ripples && (p.channels == 1 || p.channels == 4) {
        box_chain(&mut p)?;
    }
    if !ripples {
        encode(&mut p, ask)?;
    }
    Ok(p)
}

/// A sheet with holes gets its whole chain here, the colour under a hole taken from the leaf beside it; one without keeps what
/// it is.
fn cutout_chain(p: &mut Picture, force: bool) -> Read<()> {
    if !mip_chain::has_holes(&p.px) {
        return Ok(());
    }
    let (w, h) = (p.w as u32, p.h as u32);
    let total = mip_chain::chain_bytes(w, h, true) as usize;
    if total == 0 {
        return Ok(());
    }
    let mut chain = room(total)?;
    chain.extend_from_slice(&p.px);
    chain.resize(total, 0);
    if mip_chain::build_cutout_chain_inplace_mode(&mut chain, w, h, force) != 0 {
        p.px = chain;
        p.chained = true;
        p.bytes = total as i64;
    }
    Ok(())
}

/// A sheet of cells goes up as its first one, and `px` stays the whole of it.
fn cut_grid(p: &mut Picture, ask: &Ask) {
    if ask.cells() <= 1 || !ask.cut {
        return;
    }
    let (cw, ch) = (p.w / ask.grid_x.max(1), p.h / ask.grid_y.max(1));
    if cw < 1 || ch < 1 {
        return;
    }
    p.full_w = p.w;
    (p.w, p.h, p.levels) = (cw, ch, levels(cw, ch));
    p.bytes = cw as i64 * ch as i64 * p.channels as i64;
}

/// Three channels become four, so that the picture goes up as it is.
fn widen(p: &mut Picture) -> Read<()> {
    let texels = p.w as usize * p.h as usize;
    if texels * 4 > i32::MAX as usize {
        return Ok(());
    }
    let mut wide = room(texels * 4)?;
    wide.extend(p.px.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]));
    p.px = wide;
    p.channels = 4;
    p.gl_fmt = GL_RGBA8;
    p.bytes = p.px.len() as i64;
    Ok(())
}

/// The levels under the first, each texel the mean of the four above it.
fn box_chain(p: &mut Picture) -> Read<()> {
    let Some(chain) = boxed_levels(&p.px, p.w, p.h, p.channels)? else { return Ok(()) };
    p.bytes = chain.len() as i64;
    p.px = chain;
    p.chained = true;
    p.gen_mips = false;
    Ok(())
}

/// The whole chain of a picture of one or four channels, by box means. None for one that is not that, or past the size an
/// upload takes.
pub fn boxed_levels(top: &[u8], w: i32, h: i32, channels: i32) -> Read<Option<Vec<u8>>> {
    if w <= 0 || h <= 0 || w > MAX_TGA_SIDE || h > MAX_TGA_SIDE || (channels != 1 && channels != 4) {
        return Ok(None);
    }
    let (n, count) = (channels as usize, levels(w, h));
    let (mut w, mut h) = (w as usize, h as usize);
    let total: usize = (0..count).map(|l| (w >> l).max(1) * (h >> l).max(1) * n).sum();
    let Some(top) = top.get(..w * h * n).filter(|_| total <= i32::MAX as usize) else { return Ok(None) };
    let mut chain = room(total)?;
    chain.extend_from_slice(top);
    chain.resize(total, 0);
    let mut from = 0;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w >> 1).max(1), (h >> 1).max(1));
        let (above, below) = chain[from..].split_at_mut(w * h * n);
        let below = &mut below[..nw * nh * n];
        if n == 4 { box_level::<4>(above, w, h, below, nw) } else { box_level::<1>(above, w, h, below, nw) }
        from += w * h * n;
        (w, h) = (nw, nh);
    }
    Ok(Some(chain))
}

fn box_level<const N: usize>(above: &[u8], w: usize, h: usize, below: &mut [u8], nw: usize) {
    let above = above.as_chunks::<N>().0;
    for (y, row) in below.as_chunks_mut::<N>().0.chunks_exact_mut(nw).enumerate() {
        let r0 = &above[y * 2 * w..][..w];
        let r1 = if y * 2 + 1 < h { &above[(y * 2 + 1) * w..][..w] } else { r0 };
        let mean = |a: &[u8; N], b: &[u8; N], c: &[u8; N], d: &[u8; N]| {
            core::array::from_fn(|k| ((a[k] as u32 + b[k] as u32 + c[k] as u32 + d[k] as u32 + 2) >> 2) as u8)
        };
        if w == 1 {
            row[0] = mean(&r0[0], &r0[0], &r1[0], &r1[0]);
            continue;
        }
        for ((to, a), b) in row.iter_mut().zip(r0.as_chunks::<2>().0).zip(r1.as_chunks::<2>().0) {
            *to = mean(&a[0], &a[1], &b[0], &b[1]);
        }
    }
}

/// A chain of texels stored as blocks: four or eight times smaller, for a picture that stays as it is.
fn encode(p: &mut Picture, ask: &Ask) -> Read<()> {
    if !ask.encode || ask.data || !p.chained || !ask.mip || ask.urgent || ask.nearest || p.full_w != 0 || p.channels != 4 {
        return Ok(());
    }
    if p.w < TGA_BCN_MIN_SIDE || p.h < TGA_BCN_MIN_SIDE || p.w & 3 != 0 || p.h & 3 != 0 || ask.ends(b"_n") {
        return Ok(());
    }
    let bc3 = p.cov != tex_coverage::COV_OPAQUE || ask.env_map;
    let channels = if bc3 { 4 } else { 3 };
    let (mut w, mut h) = (p.w, p.h);
    let mut total = 0;
    for _ in 0..p.levels {
        total += level_size(w, h, channels);
        (w, h) = (half(w), half(h));
    }
    let mut blocks = zeroed(total)?;
    (w, h) = (p.w, p.h);
    let (mut from, mut to) = (0, 0);
    for _ in 0..p.levels {
        let (texels, size) = (w as usize * h as usize * 4, level_size(w, h, channels));
        bcn::encode_level(&p.px[from..from + texels], w as u32, h as u32, bc3, &mut blocks[to..to + size]);
        from += texels;
        to += size;
        (w, h) = (half(w), half(h));
    }
    p.px = blocks;
    p.own = true;
    p.compressed = true;
    p.chained = false;
    p.gen_mips = false;
    p.channels = channels;
    p.gl_fmt = gl_format(if bc3 { DdsFmt::Bc3 as u8 } else { DdsFmt::Bc1 as u8 });
    p.bytes = total as i64;
    Ok(())
}

// ---- DDS ----

fn dds_picture(raw: &[u8], ask: &Ask) -> Read<Picture> {
    let i = dds::parse_dds(raw);
    let good = i.err == dds::ERR_OK;
    if good && i.faces == 1 {
        if ask.preview && ask.cells() <= 1 {
            if let Some(p) = tail(raw, &i, 0)? {
                return Ok(p);
            }
        }
        if let Some(p) = capped(raw, &i, ask)? {
            return Ok(p);
        }
    }
    if !good {
        return Err(dds_why(&i));
    }
    if dds_prepare_alloc_size(i.chain_bytes, DDS_PREFIX) <= 0 {
        return Err(line!("chain size {} overflows buffer", i.chain_bytes));
    }
    if i.faces != 1 {
        return Err(line!("{} faces -- a cube map is not a registry texture", i.faces));
    }
    let gl = gl_format(i.format);
    if gl == 0 {
        return Err(line!("{} has no GL internal format", fmt_name(i.format)));
    }
    let mut p = Picture {
        px: padded_chain(raw, &i)?,
        w: i.w,
        h: i.h,
        // Not the levels down to one texel: one that could not be rebuilt repeats a single block.
        levels: i.present,
        channels: i.channels,
        gl_fmt: gl,
        compressed: true,
        bytes: i.chain_bytes,
        ..Picture::default()
    };
    let name = fmt_name(i.format);
    p.covered(
        ask.data,
        |px| cov_of_blocks(px, i.w, i.h, &i),
        format_args!("DDS {name}"),
        format_args!("DDS {name}, {} channel(s)", i.channels),
    );
    p.mean_of_blocks(i.format);
    if ask.cuts && !ask.env_map && !ask.data && i.present >= 2 && i.format == DdsFmt::Bc3 as u8 {
        bcn::rewrite_bc3_mips_opts(&mut p.px, i.w as u32, i.h as u32, i.present as u32, ask.punchthrough);
    }
    Ok(p)
}

/// The coverage of the first level in `px`, `w` by `h` of the file's format.
fn cov_of_blocks(px: &[u8], w: i32, h: i32, i: &DdsInfo) -> u32 {
    bcn::coverage_stats_of_bcn(&px[..level_size(w, h, i.channels).min(px.len())], w as u32, h as u32, i.format)
}

/// The file's chain down to one texel. The levels it lacks are made from its last one for the two formats with an encoder, and
/// repeat that level's first block for the rest.
fn padded_chain(raw: &[u8], i: &DdsInfo) -> Read<Vec<u8>> {
    let total = i.chain_bytes as usize;
    if i.present == i.levels {
        if let Some(stored) = raw.get(i.data_offset as usize..).and_then(|r| r.get(..total)) {
            return copied(stored);
        }
    }
    let mut px = zeroed(total)?;
    pad_chain(raw, i, &mut px)?;
    Ok(px)
}

/// [`padded_chain`] into `dst`, which holds the chain exactly.
pub fn pad_chain(raw: &[u8], i: &DdsInfo, dst: &mut [u8]) -> Read<()> {
    let Some(st) = dds::copy_present(raw, i, dst) else { return Ok(()) };
    if st.copied_levels == i.levels {
        return Ok(());
    }
    let encodes = i.format == DdsFmt::Bc1 as u8 || i.format == DdsFmt::Bc3 as u8;
    if !(i.faces == 1 && encodes && make_levels(dst, i.format, &st)?) {
        dds::pad_repeat(i, &st, dst);
    }
    Ok(())
}

/// Every level under the last one copied: that one decoded, boxed down to a texel and encoded again. False when there is no
/// room to stage it, and nothing was written.
fn make_levels(chain: &mut [u8], fmt: u8, st: &CopyState) -> Read<bool> {
    let bc3 = fmt == DdsFmt::Bc3 as u8;
    let channels = if bc3 { 4 } else { 3 };
    let (w, h) = (st.last_w, st.last_h);
    let lay = mip_chain::chain_layout(w as u32, h as u32, true, dds::MAX_LEVELS);
    if lay.levels == 0 || lay.total > i32::MAX as u64 {
        return Ok(false);
    }
    let mut all = zeroed(lay.total as usize)?;
    let texels = w as usize * h as usize;
    let at = st.last_off as usize;
    let Some(last) = chain.get(at..).and_then(|c| c.get(..level_size(w, h, channels))) else { return Ok(false) };
    if !bcn::unpack(last, w as u32, h as u32, fmt, &mut all[..texels * 4]) {
        return Ok(false);
    }
    if !bc3 {
        for k in (0..texels).rev() {
            let [r, g, b] = [all[k * 3], all[k * 3 + 1], all[k * 3 + 2]];
            all[k * 4..k * 4 + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    mip_chain::build_mips_in_chain(&mut all, &lay);
    let mut to = at + level_size(w, h, channels);
    for l in 1..lay.levels as usize {
        let (lw, lh, from) = (lay.lw[l], lay.lh[l], lay.off[l] as usize);
        let size = level_size(lw as i32, lh as i32, channels);
        let Some(out) = chain.get_mut(to..).and_then(|c| c.get_mut(..size)) else { break };
        bcn::encode_level(&all[from..from + lw as usize * lh as usize * 4], lw, lh, bc3, out);
        to += size;
    }
    Ok(true)
}

/// The levels of a stored chain from the first one no larger than `side`: how many are above it, its size, and where in the file
/// it starts. None for a chain that is that small, or whose file stops short of it.
fn cut_at(i: &DdsInfo, side: i32) -> Option<(i32, i32, i32, u64)> {
    if i.w.max(i.h) <= side {
        return None;
    }
    let (mut l, mut w, mut h, mut skip) = (0, i.w, i.h, i.data_offset as u64);
    while w.max(h) > side {
        skip += dds::level_size_u64(w, h, i.channels);
        (l, w, h) = (l + 1, half(w), half(h));
    }
    (l < i.present).then_some((l, w, h, skip))
}

/// The stored blocks of the levels from the first one no larger than `side` down, where `raw` starts `origin` bytes into the
/// file.
fn small_levels(raw: &[u8], i: &DdsInfo, origin: u64, side: i32) -> Read<Option<Picture>> {
    let gl = gl_format(i.format);
    let Some((first, w, h, at)) = cut_at(i, side).filter(|_| gl != 0) else { return Ok(None) };
    let (mut lw, mut lh, mut bytes) = (w, h, 0u64);
    for _ in first..i.present {
        bytes += dds::level_size_u64(lw, lh, i.channels);
        (lw, lh) = (half(lw), half(lh));
    }
    let from = at.checked_sub(origin).and_then(|a| usize::try_from(a).ok());
    let Some(stored) = from.and_then(|a| raw.get(a..)).and_then(|r| r.get(..bytes as usize)) else { return Ok(None) };
    Ok(Some(Picture {
        px: copied(stored)?,
        w,
        h,
        levels: i.present - first,
        channels: i.channels,
        gl_fmt: gl,
        compressed: true,
        bytes: bytes as i64,
        ..Picture::default()
    }))
}

/// A preview: the file's own mips from the first one no larger than [`PREVIEW_SIDE`], with nothing scanned or copied but them.
/// None, and the file is to be decoded whole, for one that is that small or has no such mips. `raw` may be a window that starts
/// `origin` bytes into the file.
pub fn tail(raw: &[u8], i: &DdsInfo, origin: u64) -> Read<Option<Picture>> {
    let Some(mut p) = small_levels(raw, i, origin, PREVIEW_SIDE)? else { return Ok(None) };
    p.tail = true;
    let (w, h) = (p.w, p.h);
    p.covered(false, |px| cov_of_blocks(px, w, h, i), format_args!(""), format_args!("DDS {} preview mip {w}x{h}", fmt_name(i.format)));
    Ok(Some(p))
}

/// A normal, specular, roughness, height or occlusion map larger than any use of it, from its first mip that is not.
fn capped(raw: &[u8], i: &DdsInfo, ask: &Ask) -> Read<Option<Picture>> {
    if i.present <= 1 || !ask.companion(i.format) {
        return Ok(None);
    }
    let Some(mut p) = small_levels(raw, i, 0, COMPANION_MAX_SIDE)? else { return Ok(None) };
    p.own = true;
    let (w, h, name) = (p.w, p.h, fmt_name(i.format));
    p.covered(
        ask.data,
        |px| cov_of_blocks(px, w, h, i),
        format_args!("DDS {name} capped {w}x{h}"),
        format_args!("DDS {name} companion {w}x{h}"),
    );
    p.mean_of_blocks(i.format);
    Ok(Some(p))
}

#[cfg(test)]
#[path = "tex_decode_tests.rs"]
mod tests;
