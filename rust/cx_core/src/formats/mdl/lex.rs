//! One line of a text model, read as the engine's `sscanf` calls read it. The scanning rules are the proved ones of
//! [`crate::alloy::assets`]; here they are put together to values.

use super::list::List;
use super::{Budget, Name, Stop, Vec3, Vec4};
use crate::alloy::assets::{
    mdl_ascii_lower, mdl_cstr_len, mdl_eq_ascii_icase, mdl_first_word_end, mdl_float_prefix_end, mdl_is_space,
    mdl_parse_bool, mdl_parse_int_or_bool, mdl_scan_int, mdl_scan_word, mdl_skip_blanks, mdl_starts_with_exact,
    mdl_word_at,
};

/// `s` from `at` on, nothing past its end.
#[inline]
pub fn from(s: &[u8], at: usize) -> &[u8] {
    s.get(at..).unwrap_or_default()
}

fn between(s: &[u8], start: usize, end: usize) -> &[u8] {
    s.get(start..end).unwrap_or_default()
}

/// The line's first word, which ends at a NUL, a tab, a line end or a space.
#[inline]
pub fn first(line: &[u8]) -> &[u8] {
    between(line, 0, mdl_first_word_end(line))
}

/// Whether `word` is the keyword, in any case.
#[inline]
pub fn is(word: &[u8], key: &str) -> bool {
    mdl_eq_ascii_icase(word, key.as_bytes())
}

/// `s` without its leading spaces and tabs.
#[inline]
pub fn skip(s: &[u8]) -> &[u8] {
    from(s, mdl_skip_blanks(s))
}

/// A block's end is a raw compare in the engine: in this case only, and the rest of the word does not matter.
#[inline]
pub fn starts(s: &[u8], lit: &str) -> bool {
    mdl_starts_with_exact(s, lit.as_bytes())
}

/// Word `i` of `s`, or nothing.
pub fn word(s: &[u8], i: i32) -> &[u8] {
    let w = mdl_word_at(s, i);
    if w.found == 0 { &[] } else { between(s, w.start, w.end) }
}

/// One `sscanf`: the fields share a cursor, and the first that does not convert ends the call.
pub struct Scan<'a> {
    s: &'a [u8],
    at: usize,
    dead: bool,
    /// How many fields converted, which is what `sscanf` returns.
    pub matched: usize,
}

impl<'a> Scan<'a> {
    pub fn new(s: &'a [u8]) -> Self {
        Scan { s: between(s, 0, mdl_cstr_len(s)), at: 0, dead: false, matched: 0 }
    }

    /// `%f`: the longest prefix of the field that is a number.
    pub fn float(&mut self, old: f32) -> f32 {
        if self.dead {
            return old;
        }
        while self.s.get(self.at).is_some_and(|c| mdl_is_space(*c)) {
            self.at += 1;
        }
        let end = mdl_float_prefix_end(self.s, self.at);
        match number(between(self.s, self.at, end)) {
            Some(v) => {
                self.at = end;
                self.matched += 1;
                v
            }
            None => {
                self.dead = true;
                old
            }
        }
    }

    /// `%d`: a sign and digits.
    pub fn int(&mut self, old: i32) -> i32 {
        if self.dead {
            return old;
        }
        let r = mdl_scan_int(self.s, self.at, old);
        if r.matched == 0 {
            self.dead = true;
            return old;
        }
        self.at = r.next_at;
        self.matched += 1;
        r.value
    }

    /// `%s`: the next run without white space; nothing when there is none.
    pub fn word(&mut self) -> &'a [u8] {
        if self.dead {
            return &[];
        }
        let w = mdl_scan_word(self.s, self.at);
        if w.found == 0 {
            self.dead = true;
            return &[];
        }
        self.at = w.end;
        self.matched += 1;
        between(self.s, w.start, w.end)
    }

    pub fn vec3(&mut self, old: Vec3) -> Vec3 {
        old.map(|v| self.float(v))
    }

    pub fn ints<const N: usize>(&mut self) -> [i32; N] {
        [0; N].map(|v| self.int(v))
    }
}

/// The value of a number's text. `inf` alone is none, `infinity` is, and a number too large is infinite.
fn number(s: &[u8]) -> Option<f32> {
    let bare = match s {
        [b'+' | b'-', rest @ ..] => rest,
        _ => s,
    };
    match bare.first()? {
        b'i' | b'I' if bare.len() < 8 => return None,
        // the one NaN the host makes, whatever its sign
        b'n' | b'N' => return Some(f32::from_bits(0xFFC0_0000)),
        _ => {}
    }
    core::str::from_utf8(s).ok()?.parse().ok()
}

pub fn float(s: &[u8], old: f32) -> f32 {
    Scan::new(s).float(old)
}

/// A whole number, or where none stands `true` or `false`.
pub fn int(s: &[u8], old: i32) -> i32 {
    mdl_parse_int_or_bool(s, old)
}

/// A field that is on for any whole number but 0.
pub fn flag(s: &[u8], old: bool) -> bool {
    int(s, i32::from(old)) != 0
}

/// `true`, `false`, `1` or `0`; anything else leaves the field as it was.
pub fn yes(s: &[u8], old: bool) -> bool {
    mdl_parse_bool(s, old)
}

pub fn vec3(s: &[u8], old: Vec3) -> Vec3 {
    Scan::new(s).vec3(old)
}

pub fn vec4(s: &[u8], old: Vec4) -> Vec4 {
    let mut sc = Scan::new(s);
    old.map(|v| sc.float(v))
}

/// The first word in lower case, nothing when there is none.
pub fn string(s: &[u8], b: &Budget) -> Result<Name, Stop> {
    lower(Scan::new(s).word(), b)
}

/// A word in ASCII lower case.
pub fn lower(w: &[u8], b: &Budget) -> Result<Name, Stop> {
    let mut n = verbatim(w, b)?;
    n.iter_mut().for_each(|c| *c = mdl_ascii_lower(*c));
    Ok(n)
}

/// A word with its case kept.
pub fn verbatim(w: &[u8], b: &Budget) -> Result<Name, Stop> {
    // no letters take no memory
    if w.is_empty() { Ok(Name::default()) } else { Ok(List::of(w.iter().copied(), b)?.boxed()) }
}

/// The letter `c` is compared by: Latin-1 in upper case, as the host compares names without case.
pub fn upper(c: u8) -> u8 {
    match c {
        b'a'..=b'z' | 0xE0..=0xF6 | 0xF8..=0xFE => c - 32,
        _ => c,
    }
}

/// The letters `w` is compared by.
pub fn fold(w: &[u8], b: &Budget) -> Result<Name, Stop> {
    Ok(List::of(w.iter().map(|c| upper(*c)), b)?.boxed())
}

/// The file's word for no name at all, in any case.
pub fn is_null(w: &[u8]) -> bool {
    is(w, "null")
}
