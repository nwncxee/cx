//! What a content pair's stages read of their material: the `parameter` lines of an `.mtr`, over the uniforms the pair's
//! stages were found to have, with an object's own values over those.

use alloc::vec::Vec;

use crate::alloy::db::scene_db::content_param_fits;
use crate::formats::mtr::{Material, integer, number};

/// Characters of a parameter name the engine compares: `Material::SetMaterialParam` @0x4c5d70 runs `strncasecmp` over 0x40.
const NAME_CHARS: usize = 64;

/// Lanes one mask entry covers.
pub const LANES_PER_MASK: usize = 128;

/// A uniform of the pair: its name as UTF-16, its type (`PARAM_KIND_*`) and the lane it reads.
#[derive(Clone, Copy)]
pub struct Uniform<'a> {
    pub name: &'a [u16],
    pub kind: u8,
    pub lane: i32,
}

/// A value an object set over the material's, as the text the script gave.
#[derive(Clone, Copy)]
pub struct Override<'a> {
    pub name: &'a [u16],
    pub value: &'a [u16],
}

/// Fills `lanes`, four floats each as their bits, and their on-masks `on`. A lane the material does not state, or states in a shape its uniform cannot take,
/// stays off, and the stage reads the uniform's own GLSL default there, as the engine's program would with no upload behind it.
pub fn fill<'a>(
    on: &mut [[u32; 4]],
    lanes: &mut [[u32; 4]],
    mtr: Option<&Material>,
    uniforms: impl Iterator<Item = Uniform<'a>>,
    overs: impl Iterator<Item = Override<'a>> + Clone,
) {
    on.fill([0; 4]);
    lanes.fill([0; 4]);
    let Some(mtr) = mtr else { return };
    for u in uniforms {
        let Ok(lane) = usize::try_from(u.lane) else { continue };
        let (Some(to), Some(mask)) = (lanes.get_mut(lane), on.get_mut(lane / LANES_PER_MASK)) else { continue };
        // the engine binds a parameter to the uniform its .mtr name spells, case for case (glGetUniformLocation); the last
        // such line wins, as each one re-uploads over the one before
        let Some(p) = mtr.params.iter().rfind(|p| same(u.name, mtr.word(p.name))) else { continue };
        let stated = mtr.values_of(p);
        let (int, mut count) = (p.int != 0, stated.len());
        let mut v = [0.0; 4];
        let n = count.min(4);
        v[..n].copy_from_slice(&stated[..n]);
        for o in overs.clone() {
            if same_blind(o.name, mtr.word(p.name))
                && let Some((n, own)) = reparse(o.value, int, count)
            {
                (count, v) = (n, own);
            }
        }
        if content_param_fits(u.kind, int, count as i32) {
            *to = v.map(f32::to_bits);
            mask[(lane / 32) & 3] |= 1 << (lane & 31);
        }
    }
}

/// An object's text, read under the material line's own type as the engine's synthetic re-parse does: an int takes its first
/// word, a one-value float its first, any other float as many of four as are numbers, and the count moves with them.
fn reparse(value: &[u16], int: bool, count: usize) -> Option<(usize, [f32; 4])> {
    let blank = |c: &u16| char::from_u32(*c as u32).is_some_and(char::is_whitespace);
    let mut words = value.split(blank).filter(|w| !w.is_empty());
    let mut v = [0.0; 4];
    if int || count == 1 {
        let word = words.next()?;
        v[0] = if int { read(word, integer)? as f32 } else { read(word, number).filter(|x| x.is_finite())? };
        return Some((1, v));
    }
    let mut n = 0;
    for (to, word) in v.iter_mut().zip(words) {
        let Some(x) = read(word, number).filter(|x| x.is_finite()) else { break };
        *to = x;
        n += 1;
    }
    (n > 0).then_some((n, v))
}

/// `word` through `parse`, which knows bytes: a character past them is in no number, and neither is 0xff.
fn read<T>(word: &[u16], parse: fn(&[u8]) -> Option<T>) -> Option<T> {
    let byte = |&c: &u16| u8::try_from(c).unwrap_or(0xff);
    let mut short = [0; 64];
    if let Some(s) = short.get_mut(..word.len()) {
        s.iter_mut().zip(word).for_each(|(to, c)| *to = byte(c));
        return parse(s);
    }
    let mut long = Vec::new();
    long.try_reserve_exact(word.len()).ok()?;
    long.extend(word.iter().map(byte));
    parse(&long)
}

fn same(a: &[u16], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| a == b as u16)
}

/// As the engine compares a name a script gave: without regard to case, over its first [`NAME_CHARS`] characters.
fn same_blind(a: &[u16], b: &[u8]) -> bool {
    let (a, b) = (&a[..a.len().min(NAME_CHARS)], &b[..b.len().min(NAME_CHARS)]);
    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| a == b as u16 || upper(a) == upper(b as u16))
}

/// The capital .NET's `OrdinalIgnoreCase` compares by: one character for one, and no character past ASCII is a letter of ASCII.
/// It is .NET's for every character a file's Latin-1 can spell; past those, 27 Greek capitals and three newer Latin ones differ.
pub(super) fn upper(c: u16) -> u16 {
    if c < 128 {
        return (c as u8).to_ascii_uppercase() as u16;
    }
    let Some(ch) = char::from_u32(c as u32) else { return c };
    let mut up = ch.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) if !u.is_ascii() => u16::try_from(u as u32).unwrap_or(c),
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloy::db::scene_db::{PARAM_KIND_FLOAT, PARAM_KIND_INT, PARAM_KIND_VEC4};
    use alloc::format;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// The lanes of (name, kind) uniforms, `None` for one that is off.
    fn lanes(text: &str, uniforms: &[(&str, u8)], overs: &[(&str, &str)]) -> Vec<Option<[f32; 4]>> {
        let mtr = Material::parse(text.as_bytes()).unwrap();
        let names: Vec<_> = uniforms.iter().map(|u| wide(u.0)).collect();
        let overs: Vec<_> = overs.iter().map(|o| (wide(o.0), wide(o.1))).collect();
        let (mut on, mut to) = ([[9; 4]; 1], alloc::vec![[9; 4]; uniforms.len()]);
        let us = names.iter().zip(uniforms).enumerate().map(|(i, (name, u))| Uniform { name, kind: u.1, lane: i as i32 });
        fill(&mut on, &mut to, Some(&mtr), us, overs.iter().map(|(name, value)| Override { name, value }));
        to.iter().enumerate().map(|(i, v)| (on[0][0] >> i & 1 != 0).then_some(v.map(f32::from_bits))).collect()
    }

    const FILE: &str = "parameter float fScale 26\nparameter float vBase 0.5 0.6 0.7\nparameter int iMode 1\n\
                        parameter float vMis 1 2\nparameter float fscale 99\n";

    #[test]
    fn a_uniform_hears_the_line_that_spells_it_and_fits_it() {
        let us = [("fScale", PARAM_KIND_FLOAT), ("vBase", PARAM_KIND_VEC4), ("iMode", PARAM_KIND_INT), ("vMis", PARAM_KIND_FLOAT), ("fNone", PARAM_KIND_FLOAT)];
        assert_eq!(lanes(FILE, &us, &[]), [Some([26.0, 0.0, 0.0, 0.0]), Some([0.5, 0.6, 0.7, 0.0]), Some([1.0, 0.0, 0.0, 0.0]), None, None]);
        let overs = [("VBASE", "0.1 0.2 x 4"), ("FSCALE", "7 8"), ("imode", "2.5"), ("fNone", "3"), ("vMis", " 4 ")];
        assert_eq!(
            lanes(FILE, &us, &overs),
            [Some([7.0, 0.0, 0.0, 0.0]), Some([0.1, 0.2, 0.0, 0.0]), Some([1.0, 0.0, 0.0, 0.0]), Some([4.0, 0.0, 0.0, 0.0]), None],
            "an int no int is read from keeps its own, and a pair cut to one value fits a float"
        );
    }

    #[test]
    fn a_script_name_is_compared_as_dotnet_does() {
        let file = |name: &str| format!("parameter float {name} 1\n");
        let got = |file: &str, uniform: &str, over: &str| lanes(file, &[(uniform, PARAM_KIND_FLOAT)], &[(over, "2")])[0].unwrap()[0];
        let long = "n".repeat(70);
        assert_eq!(got(&file(&long), &long, &format!("{}zz", "N".repeat(64))), 2.0);
        assert_eq!(got(&file(&long), &long, &"n".repeat(63)), 1.0);
        assert_eq!(got(&file("ks"), "ks", "\u{212a}\u{17f}"), 1.0, "the Kelvin sign is no k, a long s no s");
        assert_eq!((upper(0xe9), upper(0xb5), upper(0x3bc), upper(0xff), upper(0xdf), upper(0xd800)), (0xc9, 0x39c, 0x39c, 0x178, 0xdf, 0xd800));
    }

    #[test]
    fn a_text_of_any_length_is_read() {
        let long = format!("0{}5", "0".repeat(300));
        assert_eq!(lanes(FILE, &[("fScale", PARAM_KIND_FLOAT)], &[("fScale", &long)]), [Some([5.0, 0.0, 0.0, 0.0])]);
        for bad in ["", "\u{2003}", "inf", "1e99", "\u{663}", "nan"] {
            assert_eq!(lanes(FILE, &[("fScale", PARAM_KIND_FLOAT)], &[("fScale", bad)]), [Some([26.0, 0.0, 0.0, 0.0])], "{bad:?}");
        }
    }
}
