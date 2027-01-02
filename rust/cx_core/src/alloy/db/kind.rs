//! What a lit surface is beside its base: cloth with a sheen, skin, or strands of hair. It is one of them and never two, as a pixel
//! is (`cx_gbuf.glsl`), so skin and strands take the room of the sheen in a draw's record (`ext[1]`) and tell by its last
//! number that they have: up to 1 it is the sheen's roughness, from 2 to 3 the surface is skin, from 3 to 4 strands. What the
//! first three hold then, and how far the last is past its whole number, is that kind's own to say. Glass is none of them and has
//! words of its own there ([`super::glass::lanes`]).
//!
//! A material that states two kinds is the later one of this list, whatever the order of its lines.

use crate::math::scalar::floor_f32;

pub const NONE: u8 = 0;
/// A sheen. It is no mark: a record without one reads as a sheen, black for none.
pub const CLOTH: u8 = 1;
pub const SKIN: u8 = 2;
pub const STRAND: u8 = 3;

/// A `.mtr` word, in lower case, the kind it makes a surface and the number of that kind's it sets.
pub struct Word {
    pub name: &'static [u8],
    pub kind: u8,
    pub lane: u8,
    /// It is stated in degrees, and kept as the share of a whole turn they are past the last one. The others are shares already.
    pub degrees: bool,
}

const fn word(name: &'static [u8], kind: u8, lane: u8) -> Word {
    Word { name, kind, lane, degrees: false }
}

/// The words that mark a surface: each is kept as a share, 0 to 1. The sheen's are none of them.
pub const WORDS: [Word; 7] = [
    word(b"cxskin", SKIN, 0),
    word(b"cxskinsoftness", SKIN, 1),
    word(b"cxthinness", SKIN, 2),
    word(b"cxstrand", STRAND, 0),
    word(b"cxstrandroughness", STRAND, 1),
    Word { degrees: true, ..word(b"cxstrandangle", STRAND, 2) },
    word(b"cxstrandsecond", STRAND, 3),
];

/// What a surface of `kind` has for the numbers nobody stated.
const fn unstated(kind: u8) -> [f32; 4] {
    match kind {
        SKIN => [0.0, 0.5, 0.0, 2.0],
        _ => [0.0, 0.35, 0.0, 3.0],
    }
}

/// The mark of a record's `ext[1]`, [`NONE`] for one with a sheen or nothing.
pub fn of(ext1: &[f32; 4]) -> u8 {
    match ext1[3] {
        w if w >= 3.0 => STRAND,
        w if w >= 2.0 => SKIN,
        _ => NONE,
    }
}

/// The bit of `kind` in a set of them, which [`NONE`] is in none of.
pub const fn bit(kind: u8) -> u8 {
    if kind == NONE { 0 } else { 1 << (kind - 1) }
}

/// The word of that name, without regard to case.
pub fn named(name: &[u8]) -> Option<&'static Word> {
    WORDS.iter().find(|w| w.name.eq_ignore_ascii_case(name))
}

/// Sets what `w` is of in `ext1` to `v`. A surface that was of an earlier kind becomes `w`'s and loses what it had; one of a later
/// kind stays as it is.
pub fn state(ext1: &mut [f32; 4], w: &Word, v: f32) {
    let was = of(ext1);
    if was > w.kind {
        return;
    }
    if was != w.kind {
        *ext1 = unstated(w.kind);
    }
    let v = if w.degrees { v / 360.0 - floor_f32(v / 360.0) } else { v };
    let v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
    match ext1.get_mut(w.lane as usize) {
        Some(x) if w.lane < 3 => *x = v,
        // short of the next kind, in a float's own steps there
        _ => ext1[3] = f32::from(w.kind) + v * (1.0 - 1.0 / 1024.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: [f32; 4] = [0.0, 0.0, 0.0, -1.0];
    const SHEEN: [f32; 4] = [0.2, 0.3, 0.4, 1.0];

    fn stated(mut at: [f32; 4], lines: &[(&str, f32)]) -> [f32; 4] {
        for &(name, v) in lines {
            state(&mut at, named(name.as_bytes()).unwrap(), v);
        }
        at
    }

    #[test]
    fn a_surface_nobody_marked_is_of_no_kind() {
        assert_eq!([of(&PLAIN), of(&SHEEN), of(&[0.0, 0.0, 0.0, f32::NAN])], [NONE; 3]);
        assert!(named(b"cxsheencolor").is_none() && named(b"cxski").is_none() && named(b"cxskins").is_none());
    }

    #[test]
    fn a_mark_takes_the_sheens_place_and_says_the_rest_by_default() {
        assert_eq!(stated(PLAIN, &[("CxSkin", 0.75)]), [0.75, 0.5, 0.0, 2.0]);
        assert_eq!(stated(SHEEN, &[("cxskin", 1.0)]), [1.0, 0.5, 0.0, 2.0]);
        assert_eq!(stated(SHEEN, &[("CXTHINNESS", 0.25)]), [0.0, 0.5, 0.25, 2.0]);
        assert_eq!(stated(SHEEN, &[("cxstrand", 0.5)]), [0.5, 0.35, 0.0, 3.0]);
        assert_eq!(stated(SHEEN, &[("CxStrandRoughness", 0.25)]), [0.0, 0.25, 0.0, 3.0]);
    }

    #[test]
    fn strands_say_their_way_in_degrees_and_their_second_band_past_the_mark() {
        for (degrees, turn) in [(0.0, 0.0), (90.0, 0.25), (270.0, 0.75), (-90.0, 0.75), (360.0, 0.0), (450.0, 0.25), (f32::INFINITY, 0.0)] {
            assert_eq!(stated(PLAIN, &[("cxstrand", 1.0), ("cxstrandangle", degrees)]), [1.0, 0.35, turn, 3.0], "{degrees}");
        }
        for (said, kept) in [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (9.0, 1.0)] {
            let at = stated(PLAIN, &[("cxstrandsecond", said), ("cxstrand", 1.0)]);
            assert!(of(&at) == STRAND && (at[3] - 3.0 - kept).abs() < 1.0 / 512.0, "{said}: {at:?}");
        }
    }

    #[test]
    fn the_order_of_the_lines_does_not_matter() {
        let all = [("cxskin", 1.0), ("cxthinness", 0.5), ("cxskinsoftness", 0.25)];
        for k in 0..3 {
            let turned = [all[k], all[(k + 1) % 3], all[(k + 2) % 3]];
            assert_eq!(stated(PLAIN, &turned), [1.0, 0.25, 0.5, 2.0], "{k}");
        }
        for lines in [[("cxskin", 1.0), ("cxstrand", 0.5)], [("cxstrand", 0.5), ("cxskin", 1.0)]] {
            assert_eq!(stated(PLAIN, &lines), [0.5, 0.35, 0.0, 3.0], "strands before skin");
        }
    }

    #[test]
    fn no_value_makes_it_another_kind() {
        for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 2.0, 1e9] {
            for w in &WORDS {
                let mut at = PLAIN;
                state(&mut at, w, v);
                assert_eq!(of(&at), w.kind, "{v}");
                assert!(at[..3].iter().all(|x| (0.0..=1.0).contains(x)), "{at:?}");
            }
            for kind in [SKIN, STRAND] {
                let mut at = PLAIN;
                state(&mut at, &word(b"", kind, 3), v);
                assert_eq!(of(&at), kind, "{v}");
            }
        }
    }

    #[test]
    fn each_kind_has_a_bit_of_its_own() {
        assert_eq!([NONE, CLOTH, SKIN, STRAND].map(bit), [0, 1, 2, 4]);
    }
}
