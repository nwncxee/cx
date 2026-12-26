//! A PNG as RGBA pixels, bottom row first as the engine keeps its textures. NUI loads a PNG by itself, but the game's
//! texture loader does not, so CX decodes the ones its own drawing needs. Every colour type and bit depth is read;
//! an interlaced file and one larger than [`MAX_SIDE`] are refused. Checksums are not checked.

use alloc::vec;
use alloc::vec::Vec;

/// The widest and tallest picture read.
pub const MAX_SIDE: usize = 1024;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
const MAX_BITS: usize = 15;

struct Header {
    w: usize,
    h: usize,
    depth: usize,
    colour: u8,
}

impl Header {
    const fn channels(&self) -> usize {
        match self.colour {
            2 => 3,
            4 => 2,
            6 => 4,
            _ => 1,
        }
    }

    const fn row_bytes(&self) -> usize {
        (self.w * self.channels() * self.depth).div_ceil(8)
    }
}

fn be32(at: &[u8]) -> Option<usize> {
    Some(u32::from_be_bytes(at.get(..4)?.try_into().ok()?) as usize)
}

/// The chunks after the signature, each its type and its data. Ends at the first one the file cuts short.
fn chunks(file: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut rest = file.get(SIGNATURE.len()..).unwrap_or(&[]);
    core::iter::from_fn(move || {
        let len = be32(rest)?;
        let kind = rest.get(4..8)?;
        let data = rest.get(8..len.checked_add(8)?)?;
        rest = rest.get(len.checked_add(12)?..).unwrap_or(&[]);
        Some((kind, data))
    })
}

fn header(file: &[u8]) -> Option<Header> {
    if !file.starts_with(&SIGNATURE) {
        return None;
    }
    let (kind, d) = chunks(file).next()?;
    if kind != b"IHDR" || d.len() < 13 {
        return None;
    }
    let head = Header { w: be32(d)?, h: be32(&d[4..])?, depth: usize::from(d[8]), colour: d[9] };
    let depth_fits = match head.colour {
        0 => matches!(head.depth, 1 | 2 | 4 | 8 | 16),
        3 => matches!(head.depth, 1 | 2 | 4 | 8),
        2 | 4 | 6 => matches!(head.depth, 8 | 16),
        _ => false,
    };
    let sides_fit = (1..=MAX_SIDE).contains(&head.w) && (1..=MAX_SIDE).contains(&head.h);
    (depth_fits && sides_fit && d[10..13] == [0, 0, 0]).then_some(head)
}

/// The picture's width and height, or `None` for a file [`decode`] would refuse by its header.
#[must_use]
pub fn size(file: &[u8]) -> Option<(usize, usize)> {
    header(file).map(|h| (h.w, h.h))
}

/// How often a `w` x `h` picture is halved to be drawn `want` pixels long: its longer side stays `want` or more.
const fn halvings(w: usize, h: usize, want: usize) -> u32 {
    let mut side = if w > h { w } else { h };
    let mut n = 0;
    while side > 1 && side / 2 >= want {
        side /= 2;
        n += 1;
    }
    n
}

const fn halved(side: usize, times: u32) -> usize {
    let s = side >> times;
    if s == 0 { 1 } else { s }
}

/// The size [`decode_for`] gives the picture.
#[must_use]
pub fn size_for(file: &[u8], want: usize) -> Option<(usize, usize)> {
    let (w, h) = size(file)?;
    let n = halvings(w, h, want);
    Some((halved(w, n), halved(h, n)))
}

/// [`decode`], halved while it is at least twice as long as `want`, the length it is drawn at: there are no mip levels to
/// draw it from.
#[must_use]
pub fn decode_for(file: &[u8], want: usize) -> Option<Vec<u32>> {
    let (mut w, mut h) = size(file)?;
    let mut px = decode(file)?;
    for _ in 0..halvings(w, h, want) {
        let (nw, nh) = (halved(w, 1), halved(h, 1));
        for y in 0..nh {
            for x in 0..nw {
                let (x1, y1) = ((2 * x + 1).min(w - 1), (2 * y + 1).min(h - 1));
                px[y * nw + x] = mean([px[2 * y * w + 2 * x], px[2 * y * w + x1], px[y1 * w + 2 * x], px[y1 * w + x1]]);
            }
        }
        (w, h) = (nw, nh);
    }
    px.truncate(w * h);
    Some(px)
}

/// The mean of four pixels, each colour counting as much as it is opaque, so a clear pixel's colour never shows at an edge.
fn mean(four: [u32; 4]) -> u32 {
    let mut sum = [0u32; 4];
    for p in four {
        let [r, g, b, a] = p.to_le_bytes().map(u32::from);
        for (s, v) in sum.iter_mut().zip([r * a, g * a, b * a, a]) {
            *s += v;
        }
    }
    let a = sum[3];
    let colour = |v: u32| (v + a / 2).checked_div(a).unwrap_or(0) as u8;
    u32::from_le_bytes([colour(sum[0]), colour(sum[1]), colour(sum[2]), ((a + 2) / 4) as u8])
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<usize> {
        let byte = *self.data.get(self.at / 8)?;
        let bit = usize::from(byte >> (self.at % 8)) & 1;
        self.at += 1;
        Some(bit)
    }

    fn take(&mut self, n: usize) -> Option<usize> {
        let mut v = 0;
        for i in 0..n {
            v |= self.bit()? << i;
        }
        Some(v)
    }
}

/// A canonical Huffman code: how many codes each length has, and the symbols in code order.
struct Codes {
    count: [usize; MAX_BITS + 1],
    symbols: Vec<usize>,
}

impl Codes {
    fn new(lengths: &[u8]) -> Self {
        let mut count = [0; MAX_BITS + 1];
        let mut symbols = Vec::with_capacity(lengths.len());
        for bits in 1..=MAX_BITS {
            for (symbol, &len) in lengths.iter().enumerate() {
                if usize::from(len) == bits {
                    count[bits] += 1;
                    symbols.push(symbol);
                }
            }
        }
        Self { count, symbols }
    }

    fn read(&self, bits: &mut Bits) -> Option<usize> {
        let (mut code, mut first, mut index) = (0usize, 0usize, 0usize);
        for &n in &self.count[1..] {
            code |= bits.bit()?;
            if code < first + n {
                return self.symbols.get(index + code.checked_sub(first)?).copied();
            }
            index += n;
            first = (first + n) << 1;
            code <<= 1;
        }
        None
    }
}

const LEN_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
const LEN_EXTRA: [usize; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [usize; 30] =
    [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const LENGTH_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn fixed_codes() -> (Codes, Codes) {
    let mut lengths = [8u8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    (Codes::new(&lengths), Codes::new(&[5; 30]))
}

fn dynamic_codes(bits: &mut Bits) -> Option<(Codes, Codes)> {
    let (literals, distances, given) = (bits.take(5)? + 257, bits.take(5)? + 1, bits.take(4)? + 4);
    let mut lengths = [0u8; 19];
    for &at in &LENGTH_ORDER[..given] {
        lengths[at] = bits.take(3)? as u8;
    }
    let of_lengths = Codes::new(&lengths);
    let mut all: Vec<u8> = Vec::with_capacity(literals + distances);
    while all.len() < literals + distances {
        let (value, times) = match of_lengths.read(bits)? {
            16 => (*all.last()?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            len => (len as u8, 1),
        };
        all.resize(all.len() + times, value);
    }
    if all.len() > literals + distances {
        return None;
    }
    Some((Codes::new(&all[..literals]), Codes::new(&all[literals..])))
}

/// The blocks with codes of their own a stream of `want` bytes may have. An encoder writes one for thousands of bytes; a file
/// of tiny ones would cost far more time than its size.
const fn max_own_codes(want: usize) -> usize {
    64 + want / 256
}

/// The `want` bytes a zlib stream holds; `None` when it is damaged, holds fewer or has more blocks than [`max_own_codes`].
/// What comes after them is not read.
fn inflate(zlib: &[u8], want: usize) -> Option<Vec<u8>> {
    if zlib.len() < 2 || zlib[0] & 15 != 8 || zlib[1] & 32 != 0 {
        return None;
    }
    let mut bits = Bits { data: zlib, at: 16 };
    let mut out: Vec<u8> = Vec::with_capacity(want);
    let fixed = fixed_codes();
    let mut own;
    let mut own_codes = 0;
    while out.len() < want {
        let last = bits.bit()? == 1;
        let (literals, distances) = match bits.take(2)? {
            0 => {
                let at = bits.at.div_ceil(8);
                let len = usize::from(u16::from_le_bytes(zlib.get(at..at + 2)?.try_into().ok()?));
                out.extend_from_slice(zlib.get(at + 4..at + 4 + len)?);
                bits.at = (at + 4 + len) * 8;
                if last {
                    break;
                }
                continue;
            }
            1 => &fixed,
            2 if own_codes < max_own_codes(want) => {
                own_codes += 1;
                own = dynamic_codes(&mut bits)?;
                &own
            }
            _ => return None,
        };
        while out.len() < want {
            let symbol = literals.read(&mut bits)?;
            if symbol < 256 {
                out.push(symbol as u8);
                continue;
            }
            if symbol == 256 {
                break;
            }
            let len = LEN_BASE.get(symbol - 257)? + bits.take(LEN_EXTRA[symbol - 257])?;
            let far = distances.read(&mut bits)?;
            let from = out.len().checked_sub(DIST_BASE.get(far)? + bits.take(DIST_EXTRA[far])?)?;
            for i in from..from + len {
                out.push(out[i]);
            }
        }
        if last {
            break;
        }
    }
    out.truncate(want);
    (out.len() == want).then_some(out)
}

const fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let (a, b, c) = (left as i32, up as i32, corner as i32);
    let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
    if pa <= pb && pa <= pc {
        left
    } else if pb <= pc {
        up
    } else {
        corner
    }
}

/// Undoes one row's filter in place. `up` is the row above, already undone; `step` the bytes of one pixel, 1 at least.
fn unfilter(filter: u8, row: &mut [u8], up: &[u8], step: usize) -> bool {
    for i in 0..row.len() {
        let (left, corner) = if i >= step { (row[i - step], up[i - step]) } else { (0, 0) };
        let guess = match filter {
            0 => 0,
            1 => left,
            2 => up[i],
            3 => ((u16::from(left) + u16::from(up[i])) / 2) as u8,
            4 => paeth(left, up[i], corner),
            _ => return false,
        };
        row[i] = row[i].wrapping_add(guess);
    }
    true
}

/// Sample `i` of a row, as the file has it (16 bits kept).
fn sample(row: &[u8], i: usize, depth: usize) -> usize {
    match depth {
        16 => usize::from(u16::from_be_bytes([row[2 * i], row[2 * i + 1]])),
        8 => usize::from(row[i]),
        _ => {
            let per = 8 / depth;
            usize::from(row[i / per]) >> (8 - depth * (i % per + 1)) & ((1 << depth) - 1)
        }
    }
}

/// The file's pixels, red in the low byte, the bottom row first. `None` when it is no PNG this reads.
#[must_use]
pub fn decode(file: &[u8]) -> Option<Vec<u32>> {
    let head = header(file)?;
    let (mut palette, mut clear, mut packed): (&[u8], &[u8], Vec<u8>) = (&[], &[], Vec::new());
    for (kind, data) in chunks(file) {
        match kind {
            b"PLTE" => palette = data,
            b"tRNS" => clear = data,
            b"IDAT" => packed.extend_from_slice(data),
            _ => {}
        }
    }
    let (n, stride) = (head.channels(), head.row_bytes());
    let mut raw = inflate(&packed, (stride + 1) * head.h)?;
    let top = (1usize << head.depth) - 1;
    let keyed = |i: usize, v: usize| clear.get(2 * i..2 * i + 2).is_some_and(|k| usize::from(u16::from_be_bytes([k[0], k[1]])) == v);
    let mut px = vec![0u32; head.w * head.h];
    let mut above = vec![0u8; stride];
    for (y, line) in raw.chunks_exact_mut(stride + 1).enumerate() {
        let (filter, row) = line.split_first_mut()?;
        if !unfilter(*filter, row, &above, (n * head.depth / 8).max(1)) {
            return None;
        }
        above.copy_from_slice(row);
        let out = (head.h - 1 - y) * head.w;
        for x in 0..head.w {
            let at = |c: usize| sample(row, x * n + c, head.depth);
            let byte = |c: usize| (at(c) * 255 / top) as u8;
            let rgba = match head.colour {
                0 => [byte(0), byte(0), byte(0), if keyed(0, at(0)) { 0 } else { 255 }],
                2 => [byte(0), byte(1), byte(2), if (0..3).all(|c| keyed(c, at(c))) { 0 } else { 255 }],
                3 => {
                    let c = palette.get(3 * at(0)..3 * at(0) + 3)?;
                    [c[0], c[1], c[2], clear.get(at(0)).copied().unwrap_or(255)]
                }
                4 => [byte(0), byte(0), byte(0), byte(1)],
                _ => [byte(0), byte(1), byte(2), byte(3)],
            };
            px[out + x] = u32::from_le_bytes(rgba);
        }
    }
    Some(px)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        [&(data.len() as u32).to_be_bytes()[..], kind, data, &[0; 4]].concat()
    }

    /// A PNG whose rows (filter byte first) are stored uncompressed.
    fn png(w: u32, h: u32, depth: u8, colour: u8, extra: &[Vec<u8>], rows: &[u8]) -> Vec<u8> {
        let ihdr = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[depth, colour, 0, 0, 0]].concat();
        let len = rows.len() as u16;
        let idat = [&[0x78, 0x01, 1][..], &len.to_le_bytes(), &(!len).to_le_bytes(), rows, &[0; 4]].concat();
        [&SIGNATURE[..], &chunk(b"IHDR", &ihdr), &extra.concat(), &chunk(b"IDAT", &idat), &chunk(b"IEND", &[])].concat()
    }

    const fn px(r: u8, g: u8, b: u8, a: u8) -> u32 {
        u32::from_le_bytes([r, g, b, a])
    }

    #[test]
    fn the_bottom_row_comes_first() {
        let file = png(1, 2, 8, 6, &[], &[0, 1, 2, 3, 4, 0, 5, 6, 7, 8]);
        assert_eq!(size(&file), Some((1, 2)));
        assert_eq!(decode(&file), Some(vec![px(5, 6, 7, 8), px(1, 2, 3, 4)]));
    }

    #[test]
    fn every_filter_is_undone() {
        let rows = [1, 10, 5, 5, 2, 1, 1, 1, 3, 3, 3, 3, 4, 2, 2, 2];
        let file = png(3, 4, 8, 0, &[], &rows);
        let grey: Vec<u8> = decode(&file).unwrap().iter().map(|p| *p as u8).collect();
        assert_eq!(grey, [10, 17, 23, 8, 15, 21, 11, 16, 21, 10, 15, 20]);
        assert_eq!(decode(&png(1, 1, 8, 0, &[], &[5, 0])), None, "no such filter");
    }

    #[test]
    fn a_palette_brings_its_own_alpha() {
        let extra = [chunk(b"PLTE", &[9, 8, 7, 1, 2, 3]), chunk(b"tRNS", &[0])];
        let file = png(2, 1, 1, 3, &extra, &[0, 0b0100_0000]);
        assert_eq!(decode(&file), Some(vec![px(9, 8, 7, 0), px(1, 2, 3, 255)]));
        assert_eq!(decode(&png(1, 1, 8, 3, &[], &[0, 4])), None, "a colour the palette lacks");
    }

    #[test]
    fn a_named_colour_is_clear_and_wide_samples_keep_their_top_byte() {
        let key = [chunk(b"tRNS", &[0, 1, 0, 2, 0, 3])];
        let file = png(2, 1, 8, 2, &key, &[0, 1, 2, 3, 1, 2, 4]);
        assert_eq!(decode(&file), Some(vec![px(1, 2, 3, 0), px(1, 2, 4, 255)]));
        assert_eq!(decode(&png(1, 1, 16, 4, &[], &[0, 255, 255, 128, 0])), Some(vec![px(255, 255, 255, 127)]));
    }

    #[test]
    fn a_compressed_stream_is_read() {
        let fixed = [0x78, 0x9C, 0x4B, 0x4C, 0x84, 0x01, 0x00, 0x14, 0xE1, 0x03, 0xCB];
        assert_eq!(inflate(&fixed, 10).as_deref(), Some(&b"aaaaaaaaaa"[..]));
        assert_eq!(inflate(&fixed, 11), None, "it holds ten bytes");
    }

    /// Bits in the order a stream holds them, `n` of `v` from its lowest.
    fn put(bits: &mut Vec<bool>, v: usize, n: usize) {
        bits.extend((0..n).map(|i| v >> i & 1 == 1));
    }

    fn stream(bits: &[bool]) -> Vec<u8> {
        let mut file = vec![0x78, 0x9C];
        file.extend(bits.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |b, (i, &on)| b | u8::from(on) << i)));
        file
    }

    /// `n` blocks that bring codes of their own (one length code each for "end of block" and for a run of zeros) and no byte.
    fn empty_blocks(n: usize) -> Vec<bool> {
        let mut bits = Vec::new();
        for _ in 0..n {
            for (v, len) in [(0, 1), (2, 2), (0, 5), (0, 5), (14, 4)] {
                put(&mut bits, v, len);
            }
            for at in &LENGTH_ORDER[..18] {
                put(&mut bits, usize::from(matches!(at, 1 | 18)), 3);
            }
            put(&mut bits, 1, 1);
            put(&mut bits, 127, 7);
            put(&mut bits, 1, 1);
            put(&mut bits, 107, 7);
            put(&mut bits, 0, 1);
            put(&mut bits, 0, 1);
            put(&mut bits, 0, 1);
        }
        bits
    }

    #[test]
    fn a_stream_of_empty_blocks_is_given_up() {
        let with_ten_bytes = |n: usize| {
            let mut bits = empty_blocks(n);
            for byte in [0x4Bu8, 0x4C, 0x84, 0x01, 0x00] {
                put(&mut bits, usize::from(byte), 8);
            }
            stream(&bits)
        };
        assert_eq!(inflate(&with_ten_bytes(max_own_codes(10)), 10).as_deref(), Some(&b"aaaaaaaaaa"[..]));
        assert_eq!(inflate(&with_ten_bytes(max_own_codes(10) + 1), 10), None);
    }

    #[test]
    fn a_shipped_picture_with_its_own_codes_is_read() {
        let file = include_bytes!("../../../../tools/live/showcase/nuigrid_die.png");
        assert_eq!(size(file), Some((64, 64)));
        let px = decode(file).unwrap();
        let at = |x: usize, y: usize| px[(63 - y) * 64 + x].to_le_bytes();
        assert_eq!(at(2, 2), [0xD8, 0xC0, 0x70, 255]);
        assert_eq!(at(14, 14), [0x7A, 0x1F, 0x1F, 255]);
        assert_eq!(at(32, 40), [255, 255, 255, 255]);
        assert_eq!(at(14, 50), [0x7A, 0x1F, 0x1F, 255]);
    }

    #[test]
    fn a_picture_drawn_small_is_halved_first() {
        let file = include_bytes!("../../../../tools/live/showcase/nuigrid_die.png");
        assert_eq!(size_for(file, 40), Some((64, 64)));
        assert_eq!(size_for(file, 32), Some((32, 32)));
        assert_eq!(size_for(file, 0), Some((1, 1)));
        assert_eq!(decode_for(file, 40), decode(file));
        let small = decode_for(file, 32).unwrap();
        assert_eq!(small.len(), 32 * 32);
        assert_eq!(small[30 * 32 + 1].to_le_bytes(), [0xD8, 0xC0, 0x70, 255], "the rim is still at the top left");
        let wide = png(3, 1, 8, 0, &[], &[0, 10, 20, 90]);
        assert_eq!((size_for(&wide, 1), decode_for(&wide, 1)), (Some((1, 1)), Some(vec![px(15, 15, 15, 255)])));
    }

    #[test]
    fn a_clear_pixel_lends_an_edge_no_colour() {
        assert_eq!(mean([px(200, 100, 0, 255), px(0, 0, 0, 0), px(200, 100, 0, 255), px(9, 9, 9, 0)]), px(200, 100, 0, 128));
        assert_eq!(mean([px(9, 9, 9, 0); 4]), 0);
    }

    #[test]
    fn a_damaged_file_is_refused_wherever_it_is_cut() {
        let file = include_bytes!("../../../../tools/live/showcase/nuigrid_die.png");
        assert_eq!(decode(b"not a png"), None);
        assert_eq!(size(&png(1025, 1, 8, 0, &[], &[0])), None);
        assert_eq!(size(&png(0, 1, 8, 0, &[], &[0])), None);
        for cut in 0..file.len() - 40 {
            assert_eq!(decode(&file[..cut]), None, "cut at {cut}");
        }
        for at in 41..file.len() {
            let mut bent = file.to_vec();
            bent[at] ^= 0x55;
            let _ = decode(&bent);
        }
    }
}
