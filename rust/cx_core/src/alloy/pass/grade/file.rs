//! A look as a file: a plain `.cube` any tool reads, with the recipe in `#` comments at its head, so the game opens it again
//! with every slider where it was. The recipe is believed only while it still describes the file: its line `cube` holds the
//! sum of what follows the comments, and a file edited since opens as a finished LUT to start from instead.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use super::{BaseCube, COUNT, CURVE_MAX, CURVES, Curve, Grader, PARAMS, Recipe, SIDE, Start, each};

/// The line every look's comments start with, holding the format's number.
const MARK: &str = "# cx_color_look 1";
const CURVE_KEYS: [&str; CURVES] = ["curve_all", "curve_red", "curve_green", "curve_blue"];
/// The longest name: a resref's.
pub const NAME_MAX: usize = 16;

/// The name a player typed as the file's and the resource's: lower case, with `_` for a space or a dash.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn name_of(typed: &str) -> String {
    typed.trim().chars().map(|c| if c == ' ' || c == '-' { '_' } else { c.to_ascii_lowercase() }).collect()
}

/// Why `name` (as [`name_of`] made it) cannot be a look's, or `None` when it can.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn name_refusal(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("Give it a name first.");
    }
    if name.chars().count() > NAME_MAX {
        return Some("That name is too long: 16 letters at most.");
    }
    if !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
        return Some("A name takes only letters a to z, numbers and _");
    }
    if name == "none" {
        return Some("The game reads that name as no LUT at all.");
    }
    crate::alloy::sky::photo::saved::name_refusal(name)
}

/// What bytes sum to, line endings aside: enough to tell a file that was changed from one that was not.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sum(raw: &[u8]) -> u64 {
    raw.iter().filter(|b| **b != b'\r').fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

/// `v` in 0..1 to four places.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_unit(out: &mut String, v: f32) {
    let k = (v * 10_000.0 + 0.5) as u32;
    if k % 10_000 == 0 {
        out.push(if k == 0 { '0' } else { '1' });
        return;
    }
    out.push_str("0.");
    let (mut rest, mut place) = (k, 1000);
    while rest > 0 {
        out.push(char::from(b'0' + (rest / place) as u8));
        rest %= place;
        place /= 10;
    }
}

/// The look as a file called `name`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn write(name: &str, r: &Recipe, base: Option<&BaseCube>) -> String {
    let mut cube = String::with_capacity(SIDE * SIDE * SIDE * 21 + 64);
    let _ = writeln!(cube, "TITLE \"{name}\"\nLUT_3D_SIZE {SIDE}");
    each(&Grader::new(r, base), SIDE, |_, c| {
        for (k, v) in c.into_iter().enumerate() {
            put_unit(&mut cube, v);
            cube.push(if k == 2 { '\n' } else { ' ' });
        }
    });
    let mut out = format!("{MARK}\n# Made in NWNCX:EE's photo mode, on its Color tab, which opens it again.\n");
    for (p, v) in PARAMS.iter().zip(r.v).filter(|(p, v)| *v != p.def) {
        let _ = writeln!(out, "# {} {v}", p.key);
    }
    for (key, c) in CURVE_KEYS.iter().zip(&r.curves).filter(|(_, c)| !c.is_straight()) {
        let _ = write!(out, "# {key}");
        for [x, y] in c.points() {
            let _ = write!(out, " {x} {y}");
        }
        out.push('\n');
    }
    if let Some(s) = &r.start {
        let _ = writeln!(out, "# start {} {:016x}", s.name, s.sum);
    }
    let _ = writeln!(out, "# cube {:016x}", sum(cube.as_bytes()));
    out.push_str(&cube);
    out
}

/// Whether a file's first bytes are a look's made here.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn is_look(head: &[u8]) -> bool {
    head.starts_with(MARK.as_bytes()) && matches!(head.get(MARK.len()), Some(b'\n' | b'\r'))
}

/// Whether a file's first bytes are a 3D `.cube`'s, whoever made it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn is_cube(head: &[u8]) -> bool {
    head.split(|b| *b == b'\n').any(|l| l.trim_ascii_start().to_ascii_uppercase().starts_with(b"LUT_3D_SIZE"))
}

/// What a file's comments say.
#[derive(Debug, PartialEq)]
pub enum Read {
    /// No look of ours: a LUT from elsewhere.
    Foreign,
    /// Ours once, and changed since: what the comments say is not what the file holds.
    Changed,
    /// The recipe, and how many of its lines this build does not know.
    Look(Recipe, usize),
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn curve(words: &[&str]) -> Option<Curve> {
    if words.len() % 2 != 0 || words.len() > 2 * CURVE_MAX {
        return None;
    }
    let v: Vec<f32> = words.iter().map(|w| w.parse().ok()).collect::<Option<_>>()?;
    Curve::of(&v.chunks_exact(2).map(|p| [p[0], p[1]]).collect::<Vec<_>>())
}

/// The recipe in `raw`'s comments. A line it does not know, or cannot read, is left at its neutral value and counted.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn read(raw: &[u8]) -> Read {
    if !is_look(raw) {
        return Read::Foreign;
    }
    let (mut r, mut skipped, mut pos) = (Recipe::default(), 0, 0);
    // holds while the last comment read is a `cube` line whose sum is right
    let mut whole = false;
    // the mark, then the line that says what made it
    for (i, line) in raw.split_inclusive(|b| *b == b'\n').enumerate() {
        let Some(text) = line.strip_prefix(b"#") else { break };
        pos += line.len();
        whole = false;
        let words: Vec<&str> = core::str::from_utf8(text).unwrap_or("").split_ascii_whitespace().collect();
        if i < 2 {
            continue;
        }
        let known = match words[..] {
            ["cube", s] => {
                whole = u64::from_str_radix(s, 16) == Ok(sum(&raw[pos..]));
                true
            }
            ["start", name, s] => match u64::from_str_radix(s, 16) {
                Ok(s) if name_refusal(name).is_none() => {
                    r.start = Some(Start { name: name.to_string(), sum: s });
                    true
                }
                _ => false,
            },
            [key, ref rest @ ..] => {
                if let Some(c) = CURVE_KEYS.iter().position(|k| *k == key) {
                    curve(rest).map(|v| r.curves[c] = v).is_some()
                } else if let ([v], Some(p)) = (rest, (0..COUNT).find(|p| PARAMS[*p].key == key)) {
                    v.parse().is_ok_and(|v| r.set(p, v))
                } else {
                    false
                }
            }
            [] => true,
        };
        skipped += usize::from(!known);
    }
    if whole { Read::Look(r, skipped) } else { Read::Changed }
}
