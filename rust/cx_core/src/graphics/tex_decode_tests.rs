//! Files made by hand from the formats' own layouts; the expected values are worked out from those, not read off the decoder.
//! The bytes of every kind of picture are held by the self-check suite's record.

use super::*;
use std::vec;

fn put(f: &mut [u8], at: usize, v: u32) {
    f[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn blocks(w: usize, h: usize, block: usize) -> usize {
    w.div_ceil(4) * h.div_ceil(4) * block
}

/// A Microsoft DDS whose block `k` is `k`'s own bytes over, so that a cut shows where it was made.
fn dds(four: &[u8; 4], w: usize, h: usize, levels: usize, block: usize) -> Vec<u8> {
    let body: usize = (0..levels).map(|l| blocks((w >> l).max(1), (h >> l).max(1), block)).sum();
    let mut f = vec![0u8; 128 + body];
    f[..4].copy_from_slice(b"DDS ");
    put(&mut f, 4, 124);
    put(&mut f, 12, h as u32);
    put(&mut f, 16, w as u32);
    put(&mut f, 28, levels as u32);
    f[84..88].copy_from_slice(four);
    for (k, b) in f[128..].chunks_mut(block).enumerate() {
        b.fill((k * 7 + k / 251) as u8);
    }
    f
}

fn tga(kind: u8, w: usize, h: usize, px: usize, body: &[u8]) -> Vec<u8> {
    let mut f = vec![0u8; 18];
    f[2] = kind;
    f[12..14].copy_from_slice(&(w as u16).to_le_bytes());
    f[14..16].copy_from_slice(&(h as u16).to_le_bytes());
    f[16] = px as u8 * 8;
    f.extend_from_slice(body);
    f
}

fn made(raw: &[u8], ask: &Ask) -> Picture {
    let d = decode(raw, ask);
    d.picture.unwrap_or_else(|| panic!("refused: {}", d.why.text()))
}

const PLAIN: Ask = Ask { resref: b"wall", plt: false, tga: false, preview: false, cuts: false, env_map: false, data: false,
    punchthrough: false, mip: true, nearest: false, urgent: false, ripple: false, cut: true, grid_x: 1, grid_y: 1, encode: true, own_tga: true };

#[test]
#[cfg_attr(miri, ignore = "whole decodes of large pictures, and no unsafe code of its own")]
fn a_preview_starts_at_the_first_level_that_is_small_enough() {
    let f = dds(b"DXT5", 256, 128, 9, 16);
    let p = made(&f, &Ask { preview: true, ..PLAIN });
    let above = blocks(256, 128, 16) + blocks(128, 64, 16);
    assert!(p.tail && (p.w, p.h, p.levels) == (64, 32, 7));
    assert_eq!(p.px, &f[128 + above..]);
    assert!(p.cov_why.text().starts_with("DDS Bc3 preview mip 64x32 -> "));
    // Through a window of the same file, and through one that starts too late.
    let i = dds::parse_dds(&f);
    let from = 128 + above;
    assert_eq!(tail(&f[from - 20..], &i, from as u64 - 20).unwrap().unwrap().px, p.px);
    assert!(tail(&f[from + 1..], &i, from as u64 + 1).unwrap().is_none());
    assert!(!made(&dds(b"DXT5", 64, 64, 7, 16), &Ask { preview: true, ..PLAIN }).tail);
    // Mips that stop above the preview's size are no preview.
    assert!(!made(&dds(b"DXT5", 256, 256, 2, 16), &Ask { preview: true, ..PLAIN }).tail);
}

#[test]
#[cfg_attr(miri, ignore = "megabytes of blocks, and no unsafe code of its own")]
fn a_companion_map_past_its_side_is_cut_and_a_colour_map_is_not() {
    let f = dds(b"DXT5", 2048, 2048, 12, 16);
    let cut = made(&f, &Ask { resref: b"wall_N", ..PLAIN });
    assert!(cut.own && (cut.w, cut.h, cut.levels) == (1024, 1024, 11));
    assert_eq!(cut.px, &f[128 + blocks(2048, 2048, 16)..]);
    assert_eq!(made(&f, &PLAIN).w, 2048);
    assert_eq!(made(&dds(b"ATI2", 2048, 2048, 12, 16), &PLAIN).w, 1024);
    assert_eq!(made(&dds(b"ATI2", 1024, 1024, 11, 16), &PLAIN).w, 1024);
    assert_eq!(made(&dds(b"ATI2", 2048, 2048, 1, 16), &PLAIN).w, 2048);
}

#[test]
fn a_box_mean_rounds_to_the_nearest_and_an_odd_side_drops_its_last_texel() {
    let top = [10, 30, 200, 50, 70, 200, 200, 200, 200];
    assert_eq!(boxed_levels(&top, 3, 3, 1).unwrap().unwrap(), [&top[..], &[40]].concat());
    // One texel wide: the two rows weigh alike. (10 + 13) / 2 rounds up.
    assert_eq!(boxed_levels(&[10, 13], 1, 2, 1).unwrap().unwrap(), [10, 13, 12]);
    assert!(boxed_levels(&top, 3, 3, 3).unwrap().is_none());
    assert!(boxed_levels(&top, 4, 3, 1).unwrap().is_none());
}

#[test]
fn a_sheet_goes_up_as_its_first_cell_and_keeps_the_whole() {
    let f = tga(3, 8, 4, 1, &[9; 32]);
    let p = made(&f, &Ask { grid_x: 4, grid_y: 2, tga: true, ..PLAIN });
    assert_eq!((p.w, p.h, p.levels, p.full_w, p.bytes, p.px.len()), (2, 2, 2, 8, 4, 32));
    // More cells than texels: the sheet stays one picture.
    let p = made(&f, &Ask { grid_x: 9, grid_y: 1, tga: true, ..PLAIN });
    assert_eq!((p.w, p.full_w), (8, 0));
}

#[test]
#[cfg_attr(miri, ignore = "an encode of a whole picture, and no unsafe code of its own")]
fn a_rippling_picture_keeps_its_texels_and_only_a_power_of_two_ripples() {
    let ask = Ask { tga: true, ripple: true, ..PLAIN };
    let p = made(&tga(2, 64, 64, 4, &[200; 64 * 64 * 4]), &ask);
    assert!(!p.chained && !p.compressed && p.gen_mips && p.bytes == 64 * 64 * 4);
    let p = made(&tga(2, 68, 64, 4, &[200; 68 * 64 * 4]), &ask);
    assert!(p.compressed && p.own);
}

#[test]
fn a_run_stream_is_refused_where_it_ends() {
    let covers = |s: &[u8], n| rle_covers(s, n).err().map(|l| std::string::String::from(l.text()));
    assert_eq!(covers(&[0x82, 9, 0x01, 1, 2], 5), None);
    assert_eq!(covers(&[0x8f, 7], 2), None);
    assert_eq!(covers(&[], 2).unwrap(), "the RLE stream ends after 0 of 2 bytes");
    assert_eq!(covers(&[0x80], 8).unwrap(), "the RLE stream ends on a run byte");
    assert_eq!(covers(&[0x7f], 8).unwrap(), "an RLE literal run of 8 overruns the stream");
}

#[test]
fn only_want_of_memory_is_worth_another_try() {
    let mut d = Decoded::default();
    d.refuse(room(usize::MAX).unwrap_err());
    assert!(d.scarce && d.why.text().starts_with("OutOfMemoryException"));
    let bad = decode(b"DDS ", &Ask::default());
    assert!(bad.picture.is_none() && !bad.scarce && !bad.why.text().is_empty());
}

#[test]
fn a_line_is_cut_at_the_end_of_a_character() {
    let mut l = Line::default();
    for _ in 0..200 {
        l.write_str("é.").unwrap();
    }
    assert!(l.text().len() <= 252 && l.text().ends_with(['é', '.']));
    let mut odd = Line::of(format_args!("{}", "x".repeat(251)));
    odd.write_str("é").unwrap();
    assert_eq!(odd.text().len(), 251);
}

/// Whatever the bytes are, a decode ends in a picture whose parts agree or in a reason. `TEX_DECODE_CASES` runs more of them.
#[test]
fn no_file_is_read_or_written_past_its_end() {
    // Sixty-four bits: a long run draws more numbers than thirty-two have before they come round again.
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as usize % n
    };
    let asked = std::env::var("TEX_DECODE_CASES").ok().and_then(|n| n.parse::<u64>().ok());
    let cases = asked.unwrap_or(if cfg!(miri) { 24 } else { 6000 });
    let (mut pictures, mut refused) = (0u64, 0u64);
    for case in 0..cases {
        let most = if cfg!(miri) { 12 } else { 40 };
        let (w, h) = (1 + next(most), 1 + next(most));
        let kind = next(4);
        let mut f = match kind {
            0 => {
                let (four, block) = [(b"DXT1", 8), (b"DXT3", 16), (b"DXT5", 16), (b"ATI1", 8), (b"ATI2", 16)][next(5)];
                dds(four, w, h, 1 + next(6), block)
            }
            1 => {
                let mut f = dds(b"DX10", w, h, 1 + next(4), 16);
                f.splice(128..128, [0; 20]);
                put(&mut f, 128, 70 + next(30) as u32);
                put(&mut f, 132, 3);
                put(&mut f, 140, 1);
                f
            }
            2 => {
                let (t, px) = [(2, 3), (2, 4), (3, 1), (10, 3), (10, 4), (11, 1), (1, 1)][next(7)];
                let body: Vec<u8> = (0..w * h * px).map(|_| next(256) as u8).collect();
                let mut f = tga(t, w, h, px, &body);
                if t == 1 {
                    (f[1], f[5], f[7]) = (1, 1 + next(16) as u8, 24);
                }
                f
            }
            _ => {
                let mut f = vec![0u8; 24 + w * h * 2];
                f[..4].copy_from_slice(b"PLT ");
                put(&mut f, 8, 1 + next(12) as u32);
                put(&mut f, 12, next(2) as u32);
                put(&mut f, 16, w as u32);
                put(&mut f, 20, h as u32);
                f[24..].fill_with(|| next(256) as u8);
                f
            }
        };
        for _ in 0..next(4) {
            let head = f.len().min(if next(3) == 0 { usize::MAX } else { 148 });
            let at = next(head);
            f[at] = [0, 1, 255, 127, next(256) as u8][next(5)];
        }
        if next(3) == 0 {
            f.truncate(next(f.len() + 1));
        }
        // A quarter of the time as another kind of file than it is.
        let kind = if next(4) == 0 { next(4) } else { kind };
        let bit = next(1 << 12);
        let on = |k: usize| bit >> k & 1 != 0;
        let ask = Ask { resref: [&b"wall"[..], b"wall_n", b"", b"_ao"][next(4)], plt: kind == 3, tga: kind == 2, preview: on(0), cuts: on(1),
            env_map: on(2), data: on(3) && on(4), punchthrough: on(5), mip: !on(6), nearest: on(7) && on(8), urgent: on(9), ripple: on(10), cut: next(6) > 0,
            grid_x: [1, 1, 2, 3, -1, i32::MAX][next(6)], grid_y: [1, 1, 2, 7, 0, i32::MIN][next(6)], encode: !on(11), own_tga: next(5) > 0 };
        let d = decode(&f, &ask);
        let Some(p) = d.picture else {
            assert!(!d.why.text().is_empty(), "case {case}: no picture and no reason");
            refused += 1;
            continue;
        };
        pictures += 1;
        assert!(p.w > 0 && p.h > 0 && p.levels > 0 && !p.px.is_empty(), "case {case}");
        let texel = |w: i32, h: i32| if p.compressed { level_size(w, h, p.channels) } else { (w * h * if ask.plt { 2 } else { p.channels }) as usize };
        let whole = |n: i32| (0..n).map(|l| texel((p.w >> l).max(1), (p.h >> l).max(1))).sum::<usize>();
        // What the upload reads: every level of a chain or of blocks, or the first level of the rest.
        let reads = whole(if p.compressed || p.chained || ask.plt { p.levels } else { 1 });
        if p.full_w == 0 {
            assert!(reads <= p.px.len() && p.bytes as usize <= p.px.len(), "case {case}: {reads} of {}", p.px.len());
        } else {
            assert!(reads == p.bytes as usize && p.full_w >= p.w && reads <= p.px.len(), "case {case}");
        }
    }
    std::println!("{cases} files: {pictures} pictures, {refused} refusals");
    assert!(pictures > cases / 5 && refused > cases / 10, "{pictures} pictures and {refused} refusals of {cases}");
}
