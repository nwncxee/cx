//! `.mtr` material files, read as `SharedMaterial::ParseField` @0x5c6760 and `SharedMaterial::ExtractRenderHint` @0x5c5410
//! read them, with the words CX adds. Never refused: a line that is none is skipped, as the engine's walk skips it.
//!
//! The bytes are untrusted, a server sends them: the work is linear in the file, and what is kept of it is bounded by
//! [`MAX_PARAMS`] and [`MAX_VALUES`]. Where that or the machine's memory ends, `parameter` lines are left out and
//! [`Material::cut_short`] says so.

use alloc::vec::Vec;

use crate::alloy::assets::tables::plt_mtr::{
    mtr_clamp_emissive, mtr_clamp_ext_unit, mtr_extract_render_hint, mtr_parse_flag, mtr_sanitize_int_param,
};
use crate::alloy::db::{glass, kind};
use crate::alloy::renderer_batches::pack::{
    param_ext2_set_footprints, param_ext2_set_orm, param_parse_footprint_value, param_snow_cover_flags,
};
use crate::alloy::renderer_batches::types::{NO_WET_BIT, ParamRowPod};

/// `texture0`..`texture15`: the engine's eleven, and CX's own past them.
pub const TEXTURES: usize = 16;
/// `customShaderVS`, `customShaderFS`, `customShaderGS`.
pub const SHADERS: usize = 3;
/// The texture that is a flow map.
const FLOW_MAP: usize = 12;
/// The first of the two pictures only CX draws, in the place of `texture0` and `texture1`.
const PICTURES: usize = 13;

/// The characters of a line that count.
const LINE: usize = 512;
/// `parameter` lines kept of one file: some forty times what the largest shipped material has.
pub const MAX_PARAMS: usize = 4096;
/// The values kept of all of them.
pub const MAX_VALUES: usize = 1 << 16;

/// Where a word lies in [`Material::text`].
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Word {
    pub at: u32,
    pub len: u32,
}

/// One `parameter` line: its name and values, and whether its type word was `int`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: Word,
    pub first: u32,
    pub count: u32,
    pub int: u32,
}

/// What [`Facts::bits`] says.
pub mod bit {
    pub const TRANSPARENCY: u32 = 1;
    pub const TWO_SIDED: u32 = 1 << 1;
    pub const VOLUMETRIC: u32 = 1 << 2;
    /// A `cx_fluid_*` line or a flow map.
    pub const FLUID: u32 = 1 << 3;
    pub const FLOW: u32 = 1 << 4;
    pub const FLOW_SPEED: u32 = 1 << 5;
    pub const TURBULENCE: u32 = 1 << 6;
    pub const FOAM: u32 = 1 << 7;
    pub const VISCOSITY: u32 = 1 << 8;
    pub const THICKNESS: u32 = 1 << 9;
    pub const CLARITY: u32 = 1 << 10;
    pub const TEXTURE: u32 = 1 << 11;
    pub const SURFACE: u32 = 1 << 12;
    pub const ENABLE: u32 = 1 << 13;
    /// It states more than one [kind](crate::alloy::db::kind) of surface, and the words of all but one are not read.
    pub const TWO_KINDS: u32 = 1 << 14;
}

/// What a file says once, whatever line said it last.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facts {
    /// `bitmap` and `texture0`..`texture15`; empty for one the file does not state.
    pub textures: [Word; TEXTURES],
    pub shaders: [Word; SHADERS],
    /// 0 absent or unknown, 1 `none`, 2 `normalandspecmapped`, 3 `normaltangents`.
    pub render_hint: i32,
    /// `parameter int NWN_ALPHA_MODE`.
    pub alpha_mode: i32,
    pub sample_framebuffer: i32,
    pub flow_space: i32,
    pub fluid_mode: i32,
    pub bits: u32,
    /// x, y, speed.
    pub flow: [f32; 3],
    pub turbulence: f32,
    pub foam: f32,
    pub viscosity: f32,
    pub thickness: f32,
    pub clarity: f32,
    pub texture: f32,
    /// The last `parameter float fEmissive`: an emitter's.
    pub emissive: f32,
}

impl Default for Facts {
    fn default() -> Self {
        Facts {
            textures: Default::default(),
            shaders: Default::default(),
            render_hint: 0,
            alpha_mode: 0,
            sample_framebuffer: 0,
            flow_space: 0,
            fluid_mode: 0,
            bits: 0,
            flow: [0.0; 3],
            turbulence: 1.0,
            foam: 1.0,
            viscosity: 0.0,
            thickness: 0.0,
            clarity: 1.0,
            texture: 0.0,
            emissive: 1.0,
        }
    }
}

/// A parsed file. Its words are bytes that are characters of their own: Latin-1.
#[derive(Default, Debug)]
pub struct Material {
    pub facts: Facts,
    pub text: Vec<u8>,
    /// In the file's order.
    pub params: Vec<Param>,
    pub values: Vec<f32>,
    /// There was more than is kept.
    pub cut_short: bool,
}

impl Material {
    /// `None` where the machine has no memory for its words.
    pub fn parse(file: &[u8]) -> Option<Material> {
        let mut m = Material::default();
        for line in file.split(|&b| b == b'\n' || b == b'\r') {
            m.line(file, &line[..line.len().min(LINE)]);
        }
        m.take_words(file)?;
        if let Some(x) = m.float(b"femissive") {
            m.facts.emissive = x;
        }
        if m.kinds().count_ones() > 1 {
            m.facts.bits |= bit::TWO_KINDS;
        }
        Some(m)
    }

    pub fn word(&self, w: Word) -> &[u8] {
        self.text.get(w.at as usize..).and_then(|t| t.get(..w.len as usize)).unwrap_or(&[])
    }

    pub fn values_of(&self, p: &Param) -> &[f32] {
        self.values.get(p.first as usize..).and_then(|v| v.get(..p.count as usize)).unwrap_or(&[])
    }

    /// Whether the material names both halves of a shader pair.
    pub fn paired(&self) -> bool {
        self.facts.shaders[0].len != 0 && self.facts.shaders[1].len != 0
    }

    /// The last `float` line of that name, without regard to case.
    fn float(&self, name: &[u8]) -> Option<f32> {
        let of = |p: &&Param| p.int == 0 && p.count != 0 && self.word(p.name).eq_ignore_ascii_case(name);
        self.params.iter().rfind(of).and_then(|p| self.values_of(p).first().copied())
    }

    /// The [kinds](kind) of surface its lines state, a bit for each.
    fn kinds(&self) -> u8 {
        let stated = |p: &Param| {
            let name = self.word(p.name);
            if p.int != 0 || p.count == 0 {
                kind::NONE
            } else if name.eq_ignore_ascii_case(b"cxsheencolor") {
                if p.count > 2 { kind::CLOTH } else { kind::NONE }
            } else {
                kind::named(name).map_or(kind::NONE, |w| w.kind)
            }
        };
        self.params.iter().fold(0, |all, p| all | kind::bit(stated(p)))
    }

    /// What the `parameter` lines say of a draw, into its record's row: the stock PBR words and CX's extension words, in the
    /// file's order, so a later line wins. A name nobody reads is left alone, and an `int` line counts only where the
    /// engine's shader reads the word as one. The extension words are clamped here, so a slip of 50 reads as the most there is.
    pub fn fold(&self, row: &mut ParamRowPod) {
        // the engine uploads a parameter only to a named pair (SharedMaterial::Init @0x5c6ff0); no stock stage hears the
        // displacement
        let paired = self.paired();
        for p in &self.params {
            let v = self.values_of(p);
            let Some(&x) = v.first() else { continue };
            let name = self.word(p.name);
            let is = |b: &[u8]| name.eq_ignore_ascii_case(b);
            let unit = mtr_clamp_ext_unit;
            if is(b"cxfootprints") {
                row.ext2[1] = param_ext2_set_footprints(row.ext2[1], param_parse_footprint_value(x));
            } else if is(b"cxorm") {
                row.ext2[1] = param_ext2_set_orm(row.ext2[1], if p.int != 0 { x != 0.0 } else { x > 0.5 });
            } else if is(b"cxsnowcover") {
                // a whole number is a yes or a no, and any but 0 is a yes; what is no number at all is a no
                let cover = if p.int != 0 && x != 0.0 { 1.0 } else if x.is_nan() { 0.0 } else { x };
                row.slot_flags = param_snow_cover_flags(row.slot_flags, cover);
            } else if is(b"cxrainwetness") {
                let on = if p.int != 0 { x != 0.0 } else { x >= 0.5 };
                row.slot_flags = if on { row.slot_flags & !NO_WET_BIT } else { row.slot_flags | NO_WET_BIT };
            } else if is(b"cxsolid") {
                row.look[3][0] = glass::solid(x);
            } else if p.int != 0 {
                continue;
            } else if is(b"cxmetallic") {
                row.ext0[0] = unit(x);
            } else if is(b"cxroughness") {
                row.ext0[1] = unit(x);
            } else if is(b"cxclearcoat") {
                row.ext0[2] = unit(x);
            } else if is(b"cxclearcoatroughness") {
                row.ext0[3] = unit(x);
            } else if let Some(w) = kind::named(name) {
                kind::state(&mut row.ext1, w, x);
            } else if is(b"cxsheenroughness") {
                if kind::of(&row.ext1) == kind::NONE {
                    row.ext1[3] = unit(x);
                }
            } else if is(b"cxemissivestrength") {
                row.ext2[0] = mtr_clamp_emissive(x);
            } else if is(b"cxtransmission") {
                row.glass[0][0] = unit(x);
            } else if is(b"cxior") {
                row.glass[0][1] = glass::ior(x);
            } else if is(b"cxthickness") {
                row.glass[0][2] = glass::metres(x);
            } else if is(b"cxattenuationdistance") {
                row.glass[0][3] = glass::metres(x);
            } else if is(b"cxdiffusetransmission") {
                row.look[0][3] = unit(x);
            } else if is(b"cxbacking") {
                row.look[1][3] = glass::metres(x);
            } else if is(b"cxdispersion") {
                row.look[3][1] = unit(x);
            } else if is(b"specularity") {
                row.specularity = x;
            } else if is(b"roughness") {
                row.roughness = x;
            } else if is(b"metallicness") {
                row.metallicness = x;
            } else if paired && is(b"displacementoffset") {
                row.displacement_offset = x;
            } else if paired && is(b"displacementmultiplier") {
                row.displacement_multiplier = x;
            } else if let &[r, g, b, ..] = v {
                if is(b"cxsheencolor") {
                    if kind::of(&row.ext1) != kind::NONE {
                        continue;
                    }
                    (row.ext1[0], row.ext1[1], row.ext1[2]) = (unit(r), unit(g), unit(b));
                } else if is(b"cxattenuationcolor") {
                    row.glass[1] = [unit(r), unit(g), unit(b), 1.0];
                } else if is(b"cxpanemask") {
                    [row.look[0][0], row.look[0][1], row.look[0][2]] = glass::pane_mask(r, g, b);
                } else if is(b"cxbackingcolor") {
                    (row.look[1][0], row.look[1][1], row.look[1][2], row.look[2][3]) = (unit(r), unit(g), unit(b), 1.0);
                } else if is(b"cxbackingglow") {
                    (row.look[2][0], row.look[2][1], row.look[2][2]) = (glass::glow(r), glass::glow(g), glass::glow(b));
                } else if is(b"customspecularcolor") {
                    (row.custom_r, row.custom_g, row.custom_b) = (r, g, b);
                    // black is the engine's "no custom colour": inc_material.shd compares against it
                    row.custom_declared = if r != 0.0 || g != 0.0 || b != 0.0 { 1.0 } else { 0.0 };
                }
            }
        }
    }

    /// While a file is read its words are places in the file: a line that takes back another one leaves nothing behind.
    fn take_words(&mut self, file: &[u8]) -> Option<()> {
        let of_facts = self.facts.textures.iter().chain(&self.facts.shaders);
        let all = of_facts.chain(self.params.iter().map(|p| &p.name)).map(|w| w.len as usize).sum();
        self.text.try_reserve_exact(all).ok()?;
        let of_facts = self.facts.textures.iter_mut().chain(&mut self.facts.shaders);
        for w in of_facts.chain(self.params.iter_mut().map(|p| &mut p.name)) {
            let at = self.text.len() as u32;
            self.text.extend_from_slice(&file[w.at as usize..][..w.len as usize]);
            w.at = at;
        }
        Some(())
    }

    fn line(&mut self, file: &[u8], line: &[u8]) {
        let line = trim(line);
        if matches!(line, [] | [b'#' | b'/', ..]) {
            return;
        }
        let (key, rest) = first_word(line);
        let rest = trim(rest);
        let f = &mut self.facts;
        let word = first_word(rest).0;
        if let Some(t) = texture_of(key) {
            f.textures[t] = place(file, word);
            if t == FLOW_MAP && !word.is_empty() && !word.eq_ignore_ascii_case(b"null") {
                f.bits |= bit::FLUID;
            }
            return;
        }
        let is = |b: &[u8]| key.eq_ignore_ascii_case(b);
        let mut flag = |bit: u32| {
            if mtr_parse_flag(word, f.bits & bit != 0) { f.bits |= bit } else { f.bits &= !bit }
        };
        if is(b"parameter") {
            self.parameter(file, rest);
        } else if is(b"renderhint") {
            f.render_hint = mtr_extract_render_hint(word);
        } else if is(b"customshadervs") {
            f.shaders[0] = place(file, word);
        } else if is(b"customshaderfs") {
            f.shaders[1] = place(file, word);
        } else if is(b"customshadergs") {
            f.shaders[2] = place(file, word);
        } else if is(b"transparency") {
            flag(bit::TRANSPARENCY);
        } else if is(b"twosided") {
            flag(bit::TWO_SIDED);
        } else if is(b"volumetric") {
            flag(bit::VOLUMETRIC);
        } else if is(b"sample_framebuffer") {
            f.sample_framebuffer = whole(word, f.sample_framebuffer);
        }
    }

    /// `parameter float|int <name> <value>...`: the engine's `Parse(char*, MaterialParameter&)` @0x5c5310 reads the type word
    /// first and drops any other. A token that is no number is passed over.
    fn parameter(&mut self, file: &[u8], rest: &[u8]) {
        let (kind, rest) = first_word(rest);
        let int = kind.eq_ignore_ascii_case(b"int");
        if !int && !kind.eq_ignore_ascii_case(b"float") {
            return;
        }
        let rest = trim_start(rest);
        let (name, mut tail) = first_word(rest);
        if name.len() == rest.len() {
            return; // nothing behind the name, not even a blank
        }
        let first = self.values.len();
        // a line has at most every second character for a value
        let fits = self.params.len() < MAX_PARAMS
            && first + LINE / 2 <= MAX_VALUES
            && self.params.try_reserve(1).is_ok()
            && self.values.try_reserve(LINE / 2).is_ok();
        if !fits {
            self.cut_short = true;
            return;
        }
        loop {
            tail = trim_start(tail);
            if tail.is_empty() {
                break;
            }
            let (word, more) = first_word(tail);
            self.values.extend(number(word));
            tail = more;
        }
        let count = self.values.len() - first;
        self.params.push(Param { name: place(file, name), first: first as u32, count: count as u32, int: int as u32 });
        self.facts.known(name, &self.values[first..]);
    }
}

impl Facts {
    /// The `parameter` names that say something of the material itself. Of one with fewer values than it needs nothing is taken.
    fn known(&mut self, name: &[u8], v: &[f32]) {
        let is = |b: &[u8]| name.eq_ignore_ascii_case(b);
        let Some(&x) = v.first() else { return };
        if is(b"nwn_alpha_mode") {
            self.alpha_mode = mtr_sanitize_int_param(x, false, self.alpha_mode);
            return;
        }
        let bits = if is(b"cx_fluid_flow") {
            let Some(&y) = v.get(1) else { return };
            let speed = v.get(2);
            self.flow = [x, y, speed.copied().unwrap_or(0.0)];
            self.bits &= !bit::FLOW_SPEED;
            bit::FLOW | if speed.is_some() { bit::FLOW_SPEED } else { 0 }
        } else if is(b"cx_fluid_flow_space") {
            self.flow_space = mtr_sanitize_int_param(x, true, self.flow_space);
            0
        } else if is(b"cx_fluid_mode") {
            self.fluid_mode = mtr_sanitize_int_param(x, true, self.fluid_mode);
            0
        } else if is(b"cx_fluid_surface") {
            self.bits &= !bit::SURFACE;
            if mtr_sanitize_int_param(x, true, 0) > 0 { bit::SURFACE } else { 0 }
        } else if is(b"cx_fluid_enable") {
            self.bits &= !bit::ENABLE;
            if mtr_sanitize_int_param(x, true, 0) > 0 { bit::ENABLE } else { 0 }
        } else if is(b"cx_fluid_turbulence") {
            self.turbulence = x;
            bit::TURBULENCE
        } else if is(b"cx_fluid_foam") {
            self.foam = x;
            bit::FOAM
        } else if is(b"cx_fluid_viscosity") {
            self.viscosity = x;
            bit::VISCOSITY
        } else if is(b"cx_fluid_thickness") {
            self.thickness = x;
            bit::THICKNESS
        } else if is(b"cx_fluid_clarity") {
            self.clarity = x;
            bit::CLARITY
        } else if is(b"cx_fluid_texture") {
            self.texture = x;
            bit::TEXTURE
        } else {
            return;
        };
        self.bits |= bits | bit::FLUID;
    }
}

/// `bitmap` is `texture0`; a number is written as it is said, without a zero before it.
fn texture_of(key: &[u8]) -> Option<usize> {
    if key.eq_ignore_ascii_case(b"bitmap") {
        return Some(0);
    }
    let (word, digits) = key.split_at_checked(7)?;
    if !word.eq_ignore_ascii_case(b"texture") {
        return None;
    }
    let t = match digits {
        [d @ b'0'..=b'9'] => (d - b'0') as usize,
        [b'1', d @ b'0'..=b'9'] => 10 + (d - b'0') as usize,
        _ => return None,
    };
    (t < TEXTURES).then_some(t)
}

/// A blank to `char.IsWhiteSpace`, among the characters a byte can be.
const fn blank(b: u8) -> bool {
    matches!(b, 9..=13 | b' ' | 0x85 | 0xa0)
}

fn trim_start(s: &[u8]) -> &[u8] {
    &s[s.iter().position(|&b| !blank(b)).unwrap_or(s.len())..]
}

fn trim(s: &[u8]) -> &[u8] {
    trim_end(trim_start(s))
}

fn trim_end(s: &[u8]) -> &[u8] {
    &s[..s.iter().rposition(|&b| !blank(b)).map_or(0, |i| i + 1)]
}

/// The characters up to the first space or tab, and those behind it.
fn first_word(s: &[u8]) -> (&[u8], &[u8]) {
    match s.iter().position(|&b| b == b' ' || b == b'\t') {
        Some(at) => (&s[..at], &s[at + 1..]),
        None => (s, &[]),
    }
}

/// `word` as a place in `file`, which it is a part of.
fn place(file: &[u8], word: &[u8]) -> Word {
    let at = word.as_ptr().addr().wrapping_sub(file.as_ptr().addr());
    match (u32::try_from(at), file.get(at..).is_some_and(|f| f.len() >= word.len())) {
        (Ok(at), true) if !word.is_empty() => Word { at, len: word.len() as u32 },
        _ => Word::default(),
    }
}

/// What .NET lets stand behind a number: blanks (of ASCII alone), then zero characters.
fn ends(s: &[u8]) -> bool {
    let blanks = s.iter().take_while(|b| matches!(b, 9..=13 | b' ')).count();
    s[blanks..].iter().all(|&b| b == 0)
}

fn digits(s: &[u8]) -> usize {
    s.iter().take_while(|b| b.is_ascii_digit()).count()
}

/// A whole number as `int.TryParse` reads it.
pub fn integer(word: &[u8]) -> Option<i32> {
    let (minus, s) = match word {
        [b'-', s @ ..] => (true, s),
        [b'+', s @ ..] => (false, s),
        s => (false, s),
    };
    let n = digits(s);
    if n == 0 || !ends(&s[n..]) {
        return None;
    }
    let mut v = 0i64;
    for d in &s[..n] {
        v = (v * 10 + (d - b'0') as i64).min(1 << 40);
    }
    i32::try_from(if minus { -v } else { v }).ok()
}

/// `Parse(char const*, int&)` @0x446790: a whole number, else `TRUE` or `FALSE`, else what there was.
fn whole(word: &[u8], had: i32) -> i32 {
    if let Some(v) = integer(word) {
        v
    } else if word.eq_ignore_ascii_case(b"true") {
        1
    } else if word.eq_ignore_ascii_case(b"false") {
        0
    } else {
        had
    }
}

/// A number as `float.TryParse` reads it, of any number of digits, in the invariant culture.
pub fn number(word: &[u8]) -> Option<f32> {
    let sign = usize::from(matches!(word, [b'+' | b'-', ..]));
    let mut at = sign;
    let before = digits(&word[at..]);
    at += before;
    let mut behind = 0;
    if word.get(at) == Some(&b'.') {
        behind = digits(&word[at + 1..]);
        at += 1 + behind;
    }
    if before + behind == 0 {
        return name(&word[sign..], word.first() == Some(&b'-'));
    }
    if let Some(b'e' | b'E') = word.get(at) {
        let signed = at + 1 + usize::from(matches!(word.get(at + 1), Some(b'+' | b'-')));
        let n = digits(word.get(signed..).unwrap_or(&[]));
        if n > 0 {
            at = signed + n;
        }
    }
    if !ends(&word[at..]) {
        return None;
    }
    core::str::from_utf8(&word[..at]).ok()?.parse().ok()
}

/// The two numbers that are words.
fn name(s: &[u8], minus: bool) -> Option<f32> {
    let s = trim_end(s);
    if s.eq_ignore_ascii_case(b"infinity") {
        Some(if minus { f32::NEG_INFINITY } else { f32::INFINITY })
    } else if s.eq_ignore_ascii_case(b"nan") {
        Some(f32::from_bits(0xffc0_0000)) // float.NaN, whatever the sign
    } else {
        None
    }
}

pub mod effect;
mod over;
#[cfg(test)]
mod tests;
