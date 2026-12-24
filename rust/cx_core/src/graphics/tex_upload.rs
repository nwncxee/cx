//! How a decoded picture goes onto the device: the image's format and levels, and where each level it brings lies in its bytes.

use crate::alloy::tex_owned::load_decode::dds_level_size_checked;
use crate::alloy::tex_owned::residency::{vk_compressed_format, vk_pack_stride};
use crate::alloy::tex_owned::types::{VK_FMT_R8, VK_FMT_RG8, VK_FMT_RGBA8, VK_FMT_UNKNOWN};

/// More levels than any texture has.
pub const LEVELS: usize = 32;

/// How the bytes of a decoded picture are laid out.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Texels {
    /// One level, whose mips the device makes.
    #[default]
    Raw,
    /// A chain of blocks, as a `.dds` holds it.
    Blocks,
    /// A chain of a `.plt`'s pairs.
    Pairs,
    /// A chain of bytes, one or four to the texel.
    Chain,
}

/// A decoded picture, as far as its upload depends on it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Picture {
    pub bytes: i64,
    pub w: i32,
    pub h: i32,
    pub levels: i32,
    pub channels: i32,
    /// Texels to a row of the sheet the picture is the first cell of; 0 for a picture of its own.
    pub row: i32,
    pub gl_fmt: u32,
    pub texels: Texels,
    pub gen_mips: bool,
}

/// What to make and what to put in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Level `l` is the bytes `at[l]..at[l + 1]`, for the `given` levels the picture brings.
    pub at: [i64; LEVELS + 1],
    /// The image's levels.
    pub mips: i32,
    pub given: i32,
    /// Its `VK_FMT_*`, unknown when Vulkan has none for it.
    pub fmt: u8,
    pub grey: bool,
    /// The one level it brings has to be packed first: it is a cell of a sheet, or three bytes to the texel.
    pub pack: bool,
    /// The picture's bytes hold all of that.
    pub fits: bool,
}

impl Plan {
    /// Every level comes with the picture and goes up as it is: the lane that finishes later can take it.
    pub fn whole(&self) -> bool {
        !self.pack && self.mips <= self.given
    }
}

/// The plan for `p`.
pub fn plan(p: &Picture) -> Plan {
    let grey = p.channels == 1 && p.texels != Texels::Pairs;
    let (fmt, texel) = match p.texels {
        Texels::Blocks => (vk_compressed_format(p.gl_fmt), 0),
        Texels::Pairs => (VK_FMT_RG8, 2),
        Texels::Chain if grey => (VK_FMT_R8, 1),
        Texels::Chain => (VK_FMT_RGBA8, 4),
        Texels::Raw => (vk_pack_stride(p.channels, false).1, p.channels),
    };
    let raw = p.texels == Texels::Raw;
    let pack = raw && (p.row != 0 || !matches!(p.channels, 1 | 2 | 4));
    let mips = if raw && !p.gen_mips { 1 } else { p.levels };
    let given = if raw { 1 } else { mips };
    let mut out = Plan { at: [0; LEVELS + 1], mips, given, fmt, grey, pack, fits: false };
    if p.w <= 0 || p.h <= 0 || !(0..=LEVELS as i32).contains(&given) {
        return out;
    }
    if pack {
        let row = if p.row > 0 { p.row } else { p.w };
        let texels = i64::from(row) * i64::from(p.h - 1) + i64::from(p.w);
        out.fits = row >= p.w && (1..=4).contains(&p.channels) && texels.checked_mul(i64::from(p.channels)).is_some_and(|n| n <= p.bytes);
        return out;
    }
    let mut end = 0i64;
    for l in 0..given as usize {
        let (w, h) = ((p.w >> l.min(31)).max(1), (p.h >> l.min(31)).max(1));
        let size = match p.texels {
            Texels::Blocks => dds_level_size_checked(w, h, p.channels),
            _ => (i64::from(w) * i64::from(h)).saturating_mul(i64::from(texel)),
        };
        end = end.saturating_add(size);
        out.at[l + 1] = end;
    }
    out.fits = end <= p.bytes && fmt != VK_FMT_UNKNOWN;
    out
}

#[cfg(all(test, not(miri)))]
mod tests {
    use super::*;

    fn picture(texels: Texels, w: i32, h: i32, levels: i32, channels: i32, bytes: i64) -> Picture {
        Picture { bytes, w, h, levels, channels, texels, gen_mips: true, gl_fmt: 0x83F0, ..Picture::default() }
    }

    /// Sizes from the formats' own rules, by hand: 8 bytes to a 4x4 block of BC1, 16 of BC3, two bytes to a pair.
    #[test]
    fn a_chain_goes_up_level_by_level() {
        let p = plan(&picture(Texels::Blocks, 8, 6, 4, 3, 32 + 8 + 8 + 8));
        assert_eq!((p.fmt, p.mips, p.given, p.grey, p.pack, p.fits), (4, 4, 4, false, false, true));
        assert_eq!(p.at[..5], [0, 32, 40, 48, 56]);
        let p = plan(&Picture { gl_fmt: 0x83F3, ..picture(Texels::Blocks, 8, 8, 2, 4, 80) });
        assert_eq!((p.fmt, &p.at[..3], p.fits), (7, &[0, 64, 80][..], true));
        let p = plan(&picture(Texels::Pairs, 5, 3, 3, 1, 30 + 4 + 2));
        assert_eq!((p.fmt, p.grey, &p.at[..4], p.fits), (2, false, &[0, 30, 34, 36][..], true));
        for (channels, fmt, texel) in [(1, 1, 1), (4, 3, 4)] {
            let p = plan(&picture(Texels::Chain, 4, 1, 3, channels, 7 * texel));
            assert_eq!((p.fmt, p.grey, &p.at[..4], p.fits), (fmt, channels == 1, &[0, 4 * texel, 6 * texel, 7 * texel][..], true));
            assert!(p.whole());
        }
        assert!(!plan(&Picture { gl_fmt: 0x9274, ..picture(Texels::Blocks, 8, 8, 1, 3, 32) }).fits, "ETC2 has no twin");
    }

    #[test]
    fn a_single_level_is_mipped_by_the_device() {
        for (channels, fmt) in [(1, 1), (2, 2), (4, 3)] {
            let mut of = picture(Texels::Raw, 4, 4, 3, channels, 16 * i64::from(channels));
            let p = plan(&of);
            assert_eq!((p.fmt, p.mips, p.given, p.at[1], p.pack, p.fits, p.whole()), (fmt, 3, 1, of.bytes, false, true, false));
            of.gen_mips = false;
            let p = plan(&of);
            assert_eq!((p.mips, p.given, p.whole()), (1, 1, true));
        }
        let three = plan(&picture(Texels::Raw, 4, 4, 3, 3, 48));
        assert_eq!((three.fmt, three.pack, three.fits, three.whole()), (3, true, true, false));
        // The first 4x4 cell of a sheet 16 wide ends with the fourth texel of its fourth row.
        let cell = Picture { row: 16, ..picture(Texels::Raw, 4, 4, 1, 4, (3 * 16 + 4) * 4) };
        assert!(plan(&cell).fits && plan(&cell).pack && !plan(&Picture { bytes: cell.bytes - 1, ..cell }).fits);
    }

    /// Whatever the numbers say, a level never lies outside the bytes there are.
    #[test]
    fn no_level_leaves_the_bytes() {
        const ODD: [i32; 12] = [i32::MIN, -1, 0, 1, 2, 3, 5, 33, 16_384, 16_385, 65_536, i32::MAX];
        let kinds = [Texels::Raw, Texels::Blocks, Texels::Pairs, Texels::Chain];
        let mut fits = 0;
        for (n, (&w, &h)) in ODD.iter().flat_map(|w| ODD.iter().map(move |h| (w, h))).enumerate() {
            for (&levels, &channels) in ODD.iter().flat_map(|l| ODD.iter().map(move |c| (l, c))) {
                for texels in kinds {
                    for bytes in [-1, 0, 40, 1 << 20, i64::MAX] {
                        let row = if n % 3 == 0 { h } else { 0 };
                        let p = plan(&Picture { row, ..picture(texels, w, h, levels, channels, bytes) });
                        if p.fits && !p.pack {
                            fits += 1;
                            assert!((0..=LEVELS as i32).contains(&p.given));
                            assert!(p.at.windows(2).take(p.given as usize).all(|a| 0 <= a[0] && a[0] <= a[1] && a[1] <= bytes));
                        }
                    }
                }
            }
        }
        assert!(fits > 100);
    }
}
