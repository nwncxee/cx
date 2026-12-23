//! The game's classic bitmap fonts: a `.txi` glyph table over a `.tga` or `.dds` atlas.
//!
//! [`build`] packs one font into a self-contained blob the UI's font registry carries where a TrueType font
//! carries its file, and [`metrics`] / [`glyph`] draw from that blob. The blob keeps the glyphs' texels as the
//! atlas has them; a face is those texels at a whole multiple, so a letter stays sharp at every UI size.
//!
//! Everything a hak can supply is untrusted: sizes are bounded before anything is allocated, and every rectangle
//! is clamped to the atlas.

use alloc::vec;
use alloc::vec::Vec;

use crate::formats::{bcn, dds, tga};
use crate::ui::fonts::DESIGN_FONT_PX;

/// Codepage slots a `.txi` can describe.
pub const SLOTS: usize = 256;
/// Slots `0x80..=0xFF`, whose codepoints the client's codepage decides.
pub const HIGH_SLOTS: usize = 128;

/// Largest `.txi` read.
const MAX_TXI: usize = 1 << 20;
/// Largest atlas side read; the game's own largest is 1024.
const MAX_ATLAS_SIDE: i32 = 4096;
/// Largest glyph cell side, in atlas texels.
const MAX_CELL: usize = 256;
/// Line boxes a font may have, in GUI px.
const MIN_LINE: f32 = 4.0;
const MAX_LINE: f32 = 64.0;
/// Widest a glyph may draw, in GUI px.
const MAX_GLYPH_W: f32 = 128.0;
/// Bounds on the extra advance and the vertical shift, in GUI px.
const MAX_SPACING: f32 = 32.0;
/// Largest multiple of its own size a font is drawn at.
const MAX_SCALE: i32 = 8;
/// GUI px in one of the `.txi`'s units.
const PX_PER_UNIT: f32 = 100.0;

const MAGIC: [u8; 4] = *b"CXBF";
const HEAD: usize = 24;
const REC: usize = 20;

const HAS_INK: u8 = 1;
const HAS_UNDER: u8 = 2;

/// Why a font was refused.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    TxiTooLong = 1,
    NoGlyphTable = 2,
    DoubleByte = 3,
    BadMetrics = 4,
    BadAtlas = 5,
    NoLetters = 6,
}

impl Refusal {
    pub const fn text(code: u8) -> &'static str {
        match code {
            1 => "its .txi is too long",
            2 => "its .txi has no glyph table",
            3 => "it is a double-byte font",
            4 => "its .txi gives a line height, baseline or texture width out of range",
            5 => "its atlas could not be decoded",
            6 => "it does not draw every letter from A to Z in both cases",
            _ => "unknown",
        }
    }
}

/// Line height, ascent and space advance of a face, in px.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BitmapMetrics {
    pub line: f32,
    pub ascent: f32,
    pub space: f32,
}

/// One glyph of a face: its box trimmed to what it draws, the box's offset from the pen on the baseline, and its
/// advance. `ink` and `under` say whether either layer draws anything.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BitmapGlyph {
    pub w: i32,
    pub h: i32,
    pub x_off: i32,
    pub y_off: i32,
    pub advance: f32,
    pub ink: u8,
    pub under: u8,
    pub _pad: [u8; 2],
}

// ---------------------------------------------------------------------------
// The .txi
// ---------------------------------------------------------------------------

struct Txi {
    chars: usize,
    height: f32,
    baseline: f32,
    tex_width: f32,
    spacing_r: f32,
    spacing_b: f32,
    double_byte: bool,
    ul: [[f32; 2]; SLOTS],
    lr: [[f32; 2]; SLOTS],
}

fn number(s: &str) -> f32 {
    match s.parse::<f32>() {
        Ok(v) if v.is_finite() => v,
        _ => 0.0,
    }
}

/// Read a `.txi` as the engine does: a key and its value per line, keys in any case, and the two coordinate lists
/// one glyph per line. A line that is not UTF-8 is skipped.
fn parse_txi(raw: &[u8]) -> Txi {
    let mut t = Txi {
        chars: 0,
        height: 0.0,
        baseline: 0.0,
        tex_width: 0.0,
        spacing_r: 0.0,
        spacing_b: 0.0,
        double_byte: false,
        ul: [[0.0; 2]; SLOTS],
        lr: [[0.0; 2]; SLOTS],
    };
    // The list being read (0 none, 1 upper left, 2 lower right), its next slot, and the lines it has left.
    let (mut list, mut at, mut left) = (0u8, 0usize, 0usize);
    for line in raw.split(|&b| b == b'\n') {
        let Ok(line) = core::str::from_utf8(line) else {
            continue;
        };
        let mut words = line.split_ascii_whitespace();
        let Some(key) = words.next() else { continue };
        let val = words.next().unwrap_or("");
        if left > 0 {
            if key.eq_ignore_ascii_case("endlist") {
                left = 0;
                continue;
            }
            if key.parse::<f32>().is_ok() {
                if at < SLOTS {
                    let uv = [number(key), number(val)];
                    if list == 1 {
                        t.ul[at] = uv;
                    } else {
                        t.lr[at] = uv;
                    }
                }
                at += 1;
                left -= 1;
                continue;
            }
            left = 0; // a key where a coordinate should be: the list was short
        }
        let is = |k: &str| key.eq_ignore_ascii_case(k);
        let count = || val.parse::<usize>().unwrap_or(0);
        if is("numchars") {
            t.chars = count().min(SLOTS);
        } else if is("fontheight") {
            t.height = number(val);
        } else if is("baselineheight") {
            t.baseline = number(val);
        } else if is("texturewidth") {
            t.tex_width = number(val);
        } else if is("spacingr") {
            t.spacing_r = number(val);
        } else if is("spacingb") {
            t.spacing_b = number(val);
        } else if is("isdoublebyte") {
            t.double_byte = count() != 0;
        } else if is("upperleftcoords") {
            (list, at, left) = (1, 0, count());
        } else if is("lowerrightcoords") {
            (list, at, left) = (2, 0, count());
        }
    }
    t
}

// ---------------------------------------------------------------------------
// The atlas
// ---------------------------------------------------------------------------

/// A decoded atlas; row 0 is `v == 0`, the bottom of the picture, in a `.tga` and a `.dds` alike.
struct Atlas {
    w: usize,
    h: usize,
    px: usize,
    data: Vec<u8>,
}

impl Atlas {
    /// A texel's brightness and alpha. The brightest channel stands for the colour, as the caller's own tints it.
    fn texel(&self, x: usize, y: usize) -> (u8, u8) {
        let p = &self.data[(y * self.w + x) * self.px..][..self.px];
        match self.px {
            1 => (p[0], 255),
            2 => (p[0], p[1]),
            3 => (p[0].max(p[1]).max(p[2]), 255),
            _ => (p[0].max(p[1]).max(p[2]), p[3]),
        }
    }
}

fn side_ok(v: i32) -> bool {
    (1..=MAX_ATLAS_SIDE).contains(&v)
}

fn decode_atlas(raw: &[u8], is_dds: bool) -> Option<Atlas> {
    if is_dds {
        let i = dds::parse_dds(raw);
        if i.err != dds::ERR_OK || !side_ok(i.w) || !side_ok(i.h) || !bcn::decodes(i.format) {
            return None;
        }
        let blocks = raw.get(usize::try_from(i.data_offset).ok()?..)?;
        let px = bcn::pixel_bytes(i.format);
        let mut data = vec![0u8; i.w as usize * i.h as usize * px];
        return bcn::unpack(blocks, i.w as u32, i.h as u32, i.format, &mut data).then_some(Atlas {
            w: i.w as usize,
            h: i.h as usize,
            px,
            data,
        });
    }
    let i = tga::parse_tga(raw);
    if i.verdict != tga::VERDICT_PIXELS
        || !side_ok(i.w)
        || !side_ok(i.h)
        || !(1..=4).contains(&i.px)
    {
        return None;
    }
    let mut data = vec![0u8; i.w as usize * i.h as usize * i.px as usize];
    tga::decode_tga(raw, &i, &mut data).then_some(Atlas {
        w: i.w as usize,
        h: i.h as usize,
        px: i.px as usize,
        data,
    })
}

// ---------------------------------------------------------------------------
// Packing
// ---------------------------------------------------------------------------

/// Nearest whole number to a value at or above 0.
fn round_px(v: f32) -> i32 {
    if v > 0.0 { (v + 0.5) as i32 } else { 0 }
}

/// Split a texel into the two layers a one-colour text pass can draw: the ink in the text's colour, over black.
/// Black at `under` and then the colour at `ink` leave exactly what the engine's one tinted, blended texel does.
fn layers(lum: u8, alpha: u8) -> (u8, u8) {
    let (l, a) = (u32::from(lum), u32::from(alpha));
    let ink = (l * a + 127) / 255;
    let rest = 255 - ink;
    let under = if rest == 0 {
        0
    } else {
        ((a.saturating_sub(ink)) * 255 + rest / 2) / rest
    };
    (ink as u8, under.min(255) as u8)
}

struct Cell {
    code: u32,
    width: f32,
    w: usize,
    h: usize,
    /// `ink, under` per texel, top row first.
    texels: Vec<u8>,
}

impl Cell {
    fn flags(&self) -> u8 {
        let mut f = 0;
        for t in self.texels.chunks_exact(2) {
            f |= if t[0] != 0 { HAS_INK } else { 0 } | if t[1] != 0 { HAS_UNDER } else { 0 };
        }
        f
    }
}

fn cut(t: &Txi, atlas: &Atlas, slot: usize, alpha_ink: bool) -> Option<Cell> {
    let ([u0, v0], [u1, v1]) = (t.ul[slot], t.lr[slot]);
    let grid = |v: f32, n: usize| round_px(v * n as f32).min(n as i32) as usize;
    let (x0, x1) = (grid(u0, atlas.w), grid(u1, atlas.w));
    let (top, bottom) = (grid(v0, atlas.h), grid(v1, atlas.h));
    let width = (u1 - u0) * t.tex_width * PX_PER_UNIT;
    if x1 <= x0 || top <= bottom || !(width > 0.0 && width <= MAX_GLYPH_W) {
        return None;
    }
    let (w, h) = (x1 - x0, top - bottom);
    if w > MAX_CELL || h > MAX_CELL {
        return None;
    }
    let mut texels = Vec::with_capacity(w * h * 2);
    for y in (bottom..top).rev() {
        for x in x0..x1 {
            let (lum, alpha) = atlas.texel(x, y);
            let (ink, under) = if alpha_ink {
                (alpha, 0)
            } else {
                layers(lum, alpha)
            };
            texels.push(ink);
            texels.push(under);
        }
    }
    Some(Cell {
        code: 0,
        width,
        w,
        h,
        texels,
    })
}

/// Pack the font a `.txi` and its atlas describe. `high` is the client's codepage: the codepoint each of the slots
/// `0x80..=0xFF` stands for. A slot the font has no letter for is left out, so the UI's default font fills it: an
/// empty one, or one above ASCII that draws the box slot 1 (a control character) draws.
pub fn build(
    txi: &[u8],
    atlas: &[u8],
    is_dds: bool,
    high: &[u16; HIGH_SLOTS],
) -> Result<Vec<u8>, Refusal> {
    if txi.len() > MAX_TXI {
        return Err(Refusal::TxiTooLong);
    }
    let t = parse_txi(txi);
    if t.double_byte {
        return Err(Refusal::DoubleByte);
    }
    if t.chars == 0 {
        return Err(Refusal::NoGlyphTable);
    }
    let (cell_h, base) = (t.height * PX_PER_UNIT, t.baseline * PX_PER_UNIT);
    let (gap, shift) = (t.spacing_r * PX_PER_UNIT, t.spacing_b * PX_PER_UNIT);
    if !(MIN_LINE..=MAX_LINE).contains(&cell_h)
        || !(base > 0.0 && base <= cell_h)
        || !(t.tex_width > 0.0)
        || !(-MAX_SPACING..=MAX_SPACING).contains(&gap)
        || !(0.0..=MAX_SPACING).contains(&shift)
    {
        return Err(Refusal::BadMetrics);
    }
    let atlas = decode_atlas(atlas, is_dds).ok_or(Refusal::BadAtlas)?;

    let letters = || (b'A'..=b'Z').chain(b'a'..=b'z').map(usize::from);
    let inked = |slot: usize, alpha_ink: bool| {
        slot < t.chars && cut(&t, &atlas, slot, alpha_ink).is_some_and(|c| c.flags() & HAS_INK != 0)
    };
    // An atlas whose letters are all black keeps its shapes in the alpha alone.
    let alpha_ink = !letters().any(|s| inked(s, false));
    if !letters().all(|s| inked(s, alpha_ink)) {
        return Err(Refusal::NoLetters);
    }

    let box_glyph = if t.chars > 1 {
        cut(&t, &atlas, 1, alpha_ink).filter(|c| c.flags() & HAS_INK != 0)
    } else {
        None
    };
    let mut cells: Vec<Cell> = Vec::new();
    for slot in 0x20..t.chars {
        let code = if slot < 0x80 {
            slot as u32
        } else {
            u32::from(high[slot - 0x80])
        };
        if (slot >= 0x80 && (code < 0x80 || code == 0xFFFD)) || cells.iter().any(|c| c.code == code)
        {
            continue;
        }
        let Some(mut c) = cut(&t, &atlas, slot, alpha_ink) else {
            continue;
        };
        let blank = c.flags() & HAS_INK == 0;
        if blank && !matches!(code, 0x20 | 0xA0 | 0xAD) {
            continue;
        }
        if slot >= 0x7F
            && box_glyph
                .as_ref()
                .is_some_and(|b| b.w == c.w && b.h == c.h && b.texels == c.texels)
        {
            continue;
        }
        c.code = code;
        cells.push(c);
    }

    let texels: usize = cells.iter().map(|c| c.texels.len()).sum();
    let mut out = Vec::with_capacity(HEAD + cells.len() * REC + texels);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&(cells.len() as u32).to_le_bytes());
    for v in [cell_h, base, gap, shift] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let mut at = HEAD + cells.len() * REC;
    for c in &cells {
        out.extend_from_slice(&c.code.to_le_bytes());
        out.extend_from_slice(&c.width.to_le_bytes());
        out.extend_from_slice(&(c.w as u16).to_le_bytes());
        out.extend_from_slice(&(c.h as u16).to_le_bytes());
        out.extend_from_slice(&(at as u32).to_le_bytes());
        out.extend_from_slice(&[c.flags(), 0, 0, 0]);
        at += c.texels.len();
    }
    for c in &cells {
        out.extend_from_slice(&c.texels);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Drawing from a blob
// ---------------------------------------------------------------------------

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn f32_at(b: &[u8], at: usize) -> Option<f32> {
    u32_at(b, at).map(f32::from_bits).filter(|v| v.is_finite())
}

/// True when `b` is a font [`build`] packed. No TrueType or OpenType file starts with these bytes.
pub fn is_packed(b: &[u8]) -> bool {
    b.len() >= HEAD && b[..4] == MAGIC
}

/// The whole multiple of its own size a font is drawn at in a face of `px`: 1 at the UI's design size, 2 at twice
/// it, and the nearest between, never less than 1.
pub fn scale_of(px: f32) -> i32 {
    round_px(px / DESIGN_FONT_PX).clamp(1, MAX_SCALE)
}

struct Head {
    n: usize,
    cell: f32,
    base: f32,
    gap: f32,
    shift: f32,
}

fn head(b: &[u8]) -> Option<Head> {
    if !is_packed(b) {
        return None;
    }
    Some(Head {
        n: u32_at(b, 4)? as usize,
        cell: f32_at(b, 8)?,
        base: f32_at(b, 12)?,
        gap: f32_at(b, 16)?,
        shift: f32_at(b, 20)?,
    })
}

struct Rec<'a> {
    width: f32,
    w: usize,
    h: usize,
    flags: u8,
    texels: &'a [u8],
}

fn find(b: &[u8], n: usize, code: u32) -> Option<Rec<'_>> {
    let at = (0..n.min(SLOTS))
        .map(|i| HEAD + i * REC)
        .find(|&at| u32_at(b, at) == Some(code))?;
    let dims = u32_at(b, at + 8)?;
    let (w, h) = ((dims & 0xFFFF) as usize, (dims >> 16) as usize);
    let from = u32_at(b, at + 12)? as usize;
    let texels = b.get(from..from.checked_add(w * h * 2)?)?;
    Some(Rec {
        width: f32_at(b, at + 4)?,
        w,
        h,
        flags: *b.get(at + 16)?,
        texels,
    })
}

fn advance(r: &Rec<'_>, gap: f32, k: f32) -> f32 {
    round_px((r.width + gap) * k) as f32
}

/// The metrics of a packed font's face at `px`.
pub fn metrics(b: &[u8], px: f32) -> Option<BitmapMetrics> {
    let hd = head(b)?;
    let k = scale_of(px) as f32;
    let ascent = round_px((hd.base + hd.shift) * k) as f32;
    let space = find(b, hd.n, 0x20).map_or(round_px(hd.cell * k * 0.5) as f32, |r| {
        advance(&r, hd.gap, k)
    });
    Some(BitmapMetrics {
        line: round_px((hd.cell + hd.shift) * k) as f32,
        ascent,
        space,
    })
}

/// One layer's value at `(x, y)` of a `dw` by `dh` stretch of the glyph: the mean of the texels the pixel covers.
/// At a whole multiple the pixel lies inside one texel and takes its value unchanged.
fn sample(r: &Rec<'_>, layer: usize, x: usize, y: usize, dw: usize, dh: usize) -> u8 {
    let mut sum = 0u64;
    for sy in y * r.h / dh..((y + 1) * r.h).div_ceil(dh) {
        let hy = ((y + 1) * r.h).min((sy + 1) * dh) - (y * r.h).max(sy * dh);
        for sx in x * r.w / dw..((x + 1) * r.w).div_ceil(dw) {
            let hx = ((x + 1) * r.w).min((sx + 1) * dw) - (x * r.w).max(sx * dw);
            sum += (hx * hy) as u64 * u64::from(r.texels[(sy * r.w + sx) * 2 + layer]);
        }
    }
    let all = (r.w * r.h) as u64;
    ((sum + all / 2) / all) as u8
}

/// The glyph a packed font's face at `px` draws for `code`; `None` when the font has none. With `ink` and `under`
/// long enough for its `w * h` box, both layers are written there, top row first; shorter ones are left alone.
pub fn glyph(
    b: &[u8],
    px: f32,
    code: u32,
    ink: &mut [u8],
    under: &mut [u8],
) -> Option<BitmapGlyph> {
    let hd = head(b)?;
    let r = find(b, hd.n, code)?;
    let k = scale_of(px) as f32;
    let mut g = BitmapGlyph {
        advance: advance(&r, hd.gap, k),
        ..Default::default()
    };
    if r.flags == 0 || r.w == 0 || r.h == 0 {
        return Some(g);
    }
    let dw = round_px(r.width * k).max(1) as usize;
    let dh = round_px(hd.cell * k).max(1) as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (dw, dh, 0, 0);
    for y in 0..dh {
        for x in 0..dw {
            let (i, u) = (sample(&r, 0, x, y, dw, dh), sample(&r, 1, x, y, dw, dh));
            if i | u != 0 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                g.ink |= u8::from(i != 0);
                g.under |= u8::from(u != 0);
            }
        }
    }
    if x1 <= x0 {
        return Some(g);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    (g.w, g.h, g.x_off, g.y_off) = (
        w as i32,
        h as i32,
        x0 as i32,
        y0 as i32 - round_px((hd.base + hd.shift) * k),
    );
    if ink.len() >= w * h && under.len() >= w * h {
        for y in 0..h {
            for x in 0..w {
                ink[y * w + x] = sample(&r, 0, x0 + x, y0 + y, dw, dh);
                under[y * w + x] = sample(&r, 1, x0 + x, y0 + y, dw, dh);
            }
        }
    }
    Some(g)
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// The name a bitmap font is listed under: a readable one for each of the game's own, the resref for any other.
pub fn family(resref: &str) -> &str {
    const NAMES: [(&str, &str); 9] = [
        ("fnt_dialog", "Classic Dialog"),
        ("fnt_dialog16x16", "Classic Dialog Small"),
        ("fnt_dialog_big16", "Classic Dialog Medium"),
        ("fnt_dialog32x32", "Classic Dialog Large"),
        ("fnt_galahad14", "Classic Galahad"),
        ("fnt_console", "Classic Console"),
        ("fnt_13pp_chat01", "Classic Chat"),
        ("fnt_helvetica", "Classic Helvetica"),
        ("fnt_stonehenge", "Classic Stonehenge"),
    ];
    NAMES
        .iter()
        .find(|(r, _)| r.eq_ignore_ascii_case(resref))
        .map_or(resref, |&(_, n)| n)
}

/// A resource loose in `override/`; the values above it are the base game's own data and then a server's content.
pub const LOOSE: u8 = 0;

/// Where a font of two resources comes from, given where its `.txi` and its atlas do: loose when either is, else a
/// server's when either is, else the game's.
pub fn source(txi: u8, atlas: u8) -> u8 {
    if txi == LOOSE || atlas == LOOSE {
        LOOSE
    } else {
        txi.max(atlas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::string::String;

    const CELL: usize = 8;
    const COLS: usize = 16;
    const SIDE: usize = CELL * COLS;

    /// What the fixture's atlas holds at a texel of a slot's cell, as `[b, g, r, a]`: a white stem two texels wide
    /// whose height is the slot's own, a black outline at 204 to its right, nothing elsewhere.
    fn paint(slot: usize, x: usize, y: usize) -> [u8; 4] {
        let tall = if slot < 0x20 { 7 } else { 1 + slot % 7 };
        match x {
            1 | 2 if y < tall && slot != 0x20 => [255, 255, 255, 255],
            3 if y < tall && slot != 0x20 => [0, 0, 0, 204],
            _ => [0, 0, 0, 0],
        }
    }

    fn tga(paint: impl Fn(usize, usize, usize) -> [u8; 4]) -> Vec<u8> {
        let mut f = vec![0u8; 18];
        f[2] = 2;
        f[12..14].copy_from_slice(&(SIDE as u16).to_le_bytes());
        f[14..16].copy_from_slice(&(SIDE as u16).to_le_bytes());
        f[16] = 32;
        for row in 0..SIDE {
            let y = SIDE - 1 - row; // the file's first row is the picture's bottom
            for x in 0..SIDE {
                f.extend_from_slice(&paint(y / CELL * COLS + x / CELL, x % CELL, y % CELL));
            }
        }
        f
    }

    /// Glyphs 5 texels wide in 8-texel cells; one texel is `texel` GUI px.
    fn txi(texel: f32, more: &str) -> String {
        let s = SIDE as f32;
        let mut t = format!(
            "mipmap 0\r\nNumChars 256\r\nfontheight {}\r\nbaselineheight {}\r\ntexturewidth {}\r\n{more}upperleftcoords 256\r\n",
            0.08 * texel,
            0.06 * texel,
            s * 0.01 * texel
        );
        for i in 0..256 {
            t += &format!(
                "\t{} {} 0\r\n",
                (i % COLS * CELL) as f32 / s,
                1.0 - (i / COLS * CELL) as f32 / s
            );
        }
        t += "endlist\r\nlowerrightcoords 256\r\n";
        for i in 0..256 {
            t += &format!(
                "\t{} {} 0\r\n",
                (i % COLS * CELL + 5) as f32 / s,
                1.0 - ((i / COLS + 1) * CELL) as f32 / s
            );
        }
        t + "endlist\r\n"
    }

    fn latin1() -> [u16; HIGH_SLOTS] {
        core::array::from_fn(|i| 0x80 + i as u16)
    }

    fn font() -> Vec<u8> {
        build(txi(1.0, "").as_bytes(), &tga(paint), false, &latin1()).unwrap()
    }

    fn drawn(b: &[u8], px: f32, code: u32) -> (BitmapGlyph, Vec<u8>, Vec<u8>) {
        let g = glyph(b, px, code, &mut [], &mut []).unwrap();
        let n = (g.w * g.h) as usize;
        let (mut i, mut u) = (vec![0; n], vec![0; n]);
        assert_eq!(glyph(b, px, code, &mut i, &mut u), Some(g));
        (g, i, u)
    }

    #[test]
    fn a_glyph_at_the_design_size_is_the_atlas_texel_for_pixel() {
        let b = font();
        assert!(is_packed(&b));
        assert_eq!(
            metrics(&b, 18.0),
            Some(BitmapMetrics {
                line: 8.0,
                ascent: 6.0,
                space: 5.0
            })
        );
        // 'A' is slot 65: a stem of 1 + 65 % 7 = 3 rows from the top of the cell
        let (g, ink, under) = drawn(&b, 18.0, 65);
        assert_eq!((g.w, g.h, g.x_off, g.y_off, g.advance), (3, 3, 1, -6, 5.0));
        assert_eq!(ink, [255, 255, 0].repeat(3));
        assert_eq!(under, [0, 0, 204].repeat(3));
        let space = glyph(&b, 18.0, 0x20, &mut [], &mut []).unwrap();
        assert_eq!(
            (space.w, space.ink, space.under, space.advance),
            (0, 0, 0, 5.0)
        );
    }

    #[test]
    fn other_sizes_are_whole_multiples() {
        let ks = [6.0, 18.0, 26.0, 27.0, 36.0, 44.0, 45.0, 96.0, 512.0].map(scale_of);
        assert_eq!(ks, [1, 1, 1, 2, 2, 2, 3, 5, MAX_SCALE]);
        let b = font();
        let (one, ink1, under1) = drawn(&b, 18.0, 65);
        let (two, ink2, under2) = drawn(&b, 36.0, 65);
        assert_eq!(
            (two.w, two.h, two.x_off, two.y_off, two.advance),
            (6, 6, 2, -12, 10.0)
        );
        for y in 0..6 {
            for x in 0..6 {
                let at = y / 2 * one.w as usize + x / 2;
                assert_eq!((ink2[y * 6 + x], under2[y * 6 + x]), (ink1[at], under1[at]));
            }
        }
    }

    #[test]
    fn a_finer_atlas_draws_at_the_size_its_txi_asks() {
        // half a GUI px a texel, on a line box the bounds allow
        let b = build(txi(0.5, "").as_bytes(), &tga(paint), false, &latin1()).unwrap();
        assert_eq!(metrics(&b, 18.0).unwrap().line, 4.0);
        // at twice the UI size each texel is a pixel again
        let (g, ink, _) = drawn(&b, 36.0, 65);
        assert_eq!((g.w, g.h, g.advance), (3, 3, 5.0));
        assert_eq!(ink, [255, 255, 0].repeat(3));
    }

    #[test]
    fn two_layers_blend_to_the_engines_one() {
        for (lum, alpha) in [
            (255, 255),
            (0, 204),
            (255, 128),
            (204, 255),
            (0, 88),
            (77, 190),
            (0, 0),
        ] {
            let (ink, under) = layers(lum, alpha);
            for dst in [0.0f32, 0.3, 1.0] {
                let (l, a) = (f32::from(lum) / 255.0, f32::from(alpha) / 255.0);
                let engine = l * a + dst * (1.0 - a);
                let (i, u) = (f32::from(ink) / 255.0, f32::from(under) / 255.0);
                assert!(
                    (dst * (1.0 - u) * (1.0 - i) + i - engine).abs() < 1.5 / 255.0,
                    "{lum} {alpha} {dst}"
                );
            }
        }
    }

    #[test]
    fn a_slot_draws_the_codepoint_the_codepage_gives_it() {
        let mut cp = latin1();
        cp[0x9C - 0x80] = 0x015B; // cp1250's s-acute
        cp[0x81 - 0x80] = 0xFFFD;
        let b = build(txi(1.0, "").as_bytes(), &tga(paint), false, &cp).unwrap();
        assert!(glyph(&b, 18.0, 0x015B, &mut [], &mut []).is_some());
        for gone in [0x9C, 0x81, 0xFFFD, 0x41F] {
            assert!(glyph(&b, 18.0, gone, &mut [], &mut []).is_none());
        }
    }

    #[test]
    fn a_placeholder_box_or_an_empty_cell_is_no_glyph() {
        let art = tga(|slot, x, y| match slot {
            0xE9 => paint(1, x, y), // the box every control slot draws
            0xEA => [0; 4],
            _ => paint(slot, x, y),
        });
        let b = build(txi(1.0, "").as_bytes(), &art, false, &latin1()).unwrap();
        assert!(glyph(&b, 18.0, 0xE9, &mut [], &mut []).is_none());
        assert!(glyph(&b, 18.0, 0xEA, &mut [], &mut []).is_none());
        assert!(glyph(&b, 18.0, 0xEB, &mut [], &mut []).is_some());
    }

    #[test]
    fn black_letters_draw_from_their_alpha() {
        let art = tga(|s, x, y| [0, 0, 0, paint(s, x, y)[0]]);
        let b = build(txi(1.0, "").as_bytes(), &art, false, &latin1()).unwrap();
        let (g, ink, _) = drawn(&b, 18.0, 65);
        assert_eq!((g.w, g.under), (2, 0));
        assert_eq!(ink, [255; 6]);
    }

    #[test]
    fn spacing_moves_the_pen_and_the_line() {
        let b = build(
            txi(1.0, "spacingR 0.02\nspacingB 0.01\n").as_bytes(),
            &tga(paint),
            false,
            &latin1(),
        )
        .unwrap();
        assert_eq!(
            metrics(&b, 18.0),
            Some(BitmapMetrics {
                line: 9.0,
                ascent: 7.0,
                space: 7.0
            })
        );
        assert_eq!(drawn(&b, 18.0, 65).0.y_off, -7);
        assert_eq!(drawn(&b, 18.0, 65).0.advance, 7.0);
    }

    #[test]
    fn a_loose_half_makes_a_loose_font_and_a_served_half_a_served_one() {
        let of = |a, b| [source(a, b), source(b, a)];
        assert_eq!(of(LOOSE, 2), [LOOSE; 2]);
        assert_eq!(of(LOOSE, 1), [LOOSE; 2]);
        assert_eq!(of(1, 2), [2; 2]);
        assert_eq!(of(1, 1), [1; 2]);
    }

    #[test]
    fn what_is_no_font_is_refused() {
        let (t, art, cp) = (txi(1.0, ""), tga(paint), latin1());
        let no = |t: &str, art: &[u8]| build(t.as_bytes(), art, false, &cp).unwrap_err();
        assert_eq!(no("mipmap 0\n", &art), Refusal::NoGlyphTable);
        assert_eq!(no(&txi(1.0, "isdoublebyte 1\n"), &art), Refusal::DoubleByte);
        assert_eq!(
            no(&t.replace("fontheight 0.08", "fontheight nan"), &art),
            Refusal::BadMetrics
        );
        assert_eq!(
            no(&t.replace("fontheight 0.08", "fontheight 90"), &art),
            Refusal::BadMetrics
        );
        assert_eq!(no(&t, &art[..art.len() - 1]), Refusal::BadAtlas);
        assert_eq!(no(&t, b""), Refusal::BadAtlas);
        assert_eq!(
            no(&t.replace("NumChars 256", "NumChars 100"), &art),
            Refusal::NoLetters
        );
        let digits = tga(|s, x, y| {
            if (0x30..0x3A).contains(&s) {
                paint(s, x, y)
            } else {
                [0; 4]
            }
        });
        assert_eq!(no(&t, &digits), Refusal::NoLetters);
        assert_eq!(
            build(&vec![b' '; MAX_TXI + 1], &art, false, &cp),
            Err(Refusal::TxiTooLong)
        );
        assert_eq!(build(t.as_bytes(), &art, true, &cp), Err(Refusal::BadAtlas));
    }

    #[test]
    fn coordinates_off_the_atlas_and_a_cut_blob_stay_in_bounds() {
        let t = txi(1.0, "")
            .replace("\t0 ", "\t-9e9 ")
            .replace("0.0390625 ", "9e9 ");
        let _ = build(t.as_bytes(), &tga(paint), false, &latin1());
        let b = font();
        let full = drawn(&b, 18.0, 0xFF).0;
        for n in (0..b.len()).step_by(97) {
            for code in [0x20, 0x41, 0xFF] {
                let _ = glyph(&b[..n], 18.0, code, &mut [], &mut []);
            }
            let _ = metrics(&b[..n], 18.0);
        }
        assert_eq!(drawn(&b, 18.0, 0xFF).0, full);
        assert!(!is_packed(b"\0\x01\0\0"));
    }

    #[test]
    fn a_dds_atlas_draws_like_its_tga() {
        let art = tga(paint);
        let mut rgba = art[18..].to_vec();
        for p in rgba.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let mut blocks = vec![0u8; SIDE * SIDE];
        assert!(bcn::encode_level(
            &rgba,
            SIDE as u32,
            SIDE as u32,
            true,
            &mut blocks
        ));
        let mut file = Vec::new();
        for v in [SIDE as u32, SIDE as u32, 4, (SIDE * SIDE) as u32, 0] {
            file.extend_from_slice(&v.to_le_bytes());
        }
        file.extend_from_slice(&blocks);
        let b = build(txi(1.0, "").as_bytes(), &file, true, &latin1()).unwrap();
        let (g, ink, _) = drawn(&b, 18.0, 65);
        assert_eq!((g.w, g.h, g.x_off, g.y_off), (3, 3, 1, -6));
        for (have, want) in ink.iter().zip([255u8, 255, 0].repeat(3)) {
            assert!(have.abs_diff(want) <= 16, "{ink:?}");
        }
    }

    #[test]
    fn the_games_fonts_have_readable_names() {
        assert_eq!(family("fnt_galahad14"), "Classic Galahad");
        assert_eq!(family("FNT_DIALOG"), "Classic Dialog");
        assert_eq!(family("fnt_oldfell"), "fnt_oldfell");
        assert_eq!(
            Refusal::text(Refusal::DoubleByte as u8),
            "it is a double-byte font"
        );
    }
}
