//! Reading GLSL a server wrote, as it stands: declarations, defines and calls found by a walk that reads each character a
//! bounded number of times, whatever the text. Nothing here knows what a name means.

use alloc::string::String;
use alloc::vec::Vec;

use crate::alloy::core::content_stage::{ac_has_ident, ac_is_ident_cont, is_glsl_fn_ret_type};

const fn blank(b: u8) -> bool {
    matches!(b, b'\t'..=b'\r' | b' ')
}

/// A place in a text.
#[derive(Clone, Copy)]
pub(super) struct At<'a> {
    text: &'a str,
    pub at: usize,
}

impl<'a> At<'a> {
    pub fn new(text: &'a str, at: usize) -> Self {
        Self { text, at }
    }

    fn byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn skip(&mut self, f: impl Fn(u8) -> bool) -> &'a str {
        let from = self.at;
        while self.byte().is_some_and(&f) {
            self.at += 1;
        }
        &self.text[from..self.at]
    }

    /// Past any blanks, line feeds among them; whether there were some.
    pub fn gap(&mut self) -> bool {
        !self.skip(blank).is_empty()
    }

    /// Past blanks on this line; whether there were some.
    fn space(&mut self) -> bool {
        !self.skip(|b| b == b' ' || b == b'\t').is_empty()
    }

    /// The run of name characters here, which may be empty.
    pub fn word(&mut self) -> &'a str {
        self.skip(ac_is_ident_cont)
    }

    pub fn eat(&mut self, b: u8) -> bool {
        let there = self.byte() == Some(b);
        self.at += usize::from(there);
        there
    }

    /// Past the `)` that closes the bracket this is inside of, when it is within `reach` bytes.
    pub fn close(&mut self, reach: usize) -> bool {
        let mut open = 1;
        for (n, &b) in self.text.as_bytes()[self.at..].iter().take(reach).enumerate() {
            match b {
                b'(' => open += 1,
                b')' => open -= 1,
                _ => {}
            }
            if open == 0 {
                self.at += n + 1;
                return true;
            }
        }
        false
    }

    /// Past the next `b`; stays where it was without one.
    fn past(&mut self, b: u8) -> bool {
        let found = self.text.as_bytes()[self.at..].iter().position(|&c| c == b);
        self.at += found.map_or(0, |n| n + 1);
        found.is_some()
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// Past a `layout(...)` and the blanks after it.
    fn layout(&mut self) {
        let mut t = *self;
        if t.word() != "layout" {
            return;
        }
        t.gap();
        if t.eat(b'(') && t.past(b')') {
            t.gap();
            *self = t;
        }
    }

    /// Past a `[..]`, which it answers with; stays where it was without a whole one.
    fn array(&mut self) -> Option<&'a str> {
        let mut t = *self;
        if !t.eat(b'[') || !t.past(b']') {
            return None;
        }
        let array = &self.text[self.at..t.at];
        *self = t;
        Some(array)
    }

    /// Past every word of `set` that blanks follow.
    fn qualifiers(&mut self, set: &[&str]) {
        loop {
            let mut t = *self;
            if !set.contains(&t.word()) || !t.gap() {
                return;
            }
            *self = t;
        }
    }
}

const PRECISION: [&str; 3] = ["lowp", "mediump", "highp"];

/// Is `code` a uniform declaration, or the start of one?
pub(super) fn is_uniform(code: &str) -> bool {
    let mut p = At::new(code, 0);
    p.gap();
    p.layout();
    p.word() == "uniform"
}

/// A declaration's type and its declarators, up to the `;` the text ends with.
fn typed<'a>(p: At<'a>) -> Option<(&'a str, &'a str)> {
    let tail = |mut p: At<'a>| {
        let ty = p.word();
        if ty.is_empty() || !p.gap() {
            return None;
        }
        let blanks = |c: char| c.is_ascii() && blank(c as u8);
        let list = p.rest().trim_end_matches(blanks).strip_suffix(';')?.trim_end_matches(blanks);
        (!list.is_empty()).then_some((ty, list))
    };
    let mut q = p;
    // a precision may also be what a one-word declaration has for a type, so the plain reading is second
    let precise = if PRECISION.contains(&q.word()) && q.gap() { tail(q) } else { None };
    precise.or_else(|| tail(p))
}

/// `uniform <type> <list>;`: the type and the list.
pub(super) fn uniform(code: &str) -> Option<(&str, &str)> {
    let mut p = At::new(code, 0);
    p.gap();
    p.layout();
    if p.word() != "uniform" || !p.gap() {
        return None;
    }
    typed(p)
}

/// An `in`, `out`, `varying` or `attribute` declaration.
pub(super) struct Flow<'a> {
    /// Its layout and interpolation, with the blanks around them.
    pub qualifiers: &'a str,
    pub word: &'a str,
    pub ty: &'a str,
    pub list: &'a str,
}

pub(super) fn flow(code: &str) -> Option<Flow<'_>> {
    let mut p = At::new(code, 0);
    p.gap();
    p.layout();
    p.qualifiers(&["flat", "smooth", "noperspective", "centroid", "invariant"]);
    let qualifiers = &code[..p.at];
    let word = p.word();
    if !matches!(word, "in" | "out" | "varying" | "attribute") || !p.gap() {
        return None;
    }
    let (ty, list) = typed(p)?;
    Some(Flow { qualifiers, word, ty, list })
}

/// The declarators of a `[const] <type> a [= x], b;` that starts at `p`, and where it ends.
pub(super) fn global(mut p: At<'_>) -> Option<(&str, usize)> {
    p.qualifiers(&["const", "uniform", "lowp", "mediump", "highp"]);
    let ty = p.word();
    if !(is_glsl_fn_ret_type(ty) || ty.starts_with("sampler")) || !p.gap() {
        return None;
    }
    let from = p.at;
    if p.word().is_empty() {
        return None;
    }
    p.gap();
    p.array();
    p.gap();
    if p.eat(b'=') || p.eat(b',') {
        p.skip(|b| b != b';' && b != b'\n');
    }
    let list = &p.text[from..p.at];
    p.eat(b';').then_some((list, p.at))
}

/// [`global`] for a declaration with blanks ahead of it on its line.
pub(super) fn indented_global(code: &str) -> Option<&str> {
    let mut p = At::new(code, 0);
    p.space();
    global(p).map(|g| g.0)
}

/// Runs `f` at each line's start; it answers where to go on from, past what it took.
fn at_lines<'a>(text: &'a str, mut f: impl FnMut(At<'a>) -> Option<usize>) {
    let mut at = 0;
    loop {
        let from = f(At::new(text, at)).unwrap_or(at);
        let Some(feed) = text[from..].find('\n') else { return };
        at = from + feed + 1;
    }
}

/// Every name an environment declares at column 0, which keeps the locals inside its helpers out.
pub(super) fn globals(text: &str, mut f: impl FnMut(&str)) {
    at_lines(text, |p| {
        let (list, end) = global(p)?;
        items(list).iter().for_each(|i| f(i.name));
        Some(end)
    });
}

/// The functions `text` defines or declares at a line's start, in order, each once.
pub(super) fn functions(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    at_lines(text, |mut p| {
        p.space();
        p.qualifiers(&["lowp", "mediump", "highp", "const"]);
        if !is_glsl_fn_ret_type(p.word()) || !p.gap() {
            return None;
        }
        let name = p.word();
        p.gap();
        if name.is_empty() || !p.eat(b'(') {
            return None;
        }
        if !found.contains(&name) {
            found.push(name);
        }
        Some(p.at)
    });
    found
}

/// One declarator: its name, its `[..]`, what follows its `=`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Item<'a> {
    pub name: &'a str,
    pub array: Option<&'a str>,
    pub init: Option<&'a str>,
}

/// The declarators of `list`, split at commas outside brackets, so `vec4(1, 2, 3, 4)` stays whole. One that is not a
/// declarator is left out.
pub(super) fn items(list: &str) -> Vec<Item<'_>> {
    let (mut depth, mut from, mut out) = (0i32, 0, Vec::new());
    for (i, b) in list.bytes().enumerate() {
        match b {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b',' if depth == 0 => {
                out.extend(item(&list[from..i]));
                from = i + 1;
            }
            _ => {}
        }
    }
    out.extend(item(&list[from..]));
    out
}

fn item(part: &str) -> Option<Item<'_>> {
    let mut p = At::new(part, 0);
    p.gap();
    let name = p.word();
    if name.is_empty() {
        return None;
    }
    p.gap();
    let array = p.array();
    p.gap();
    let init = p.eat(b'=').then(|| p.rest());
    if init.is_some_and(str::is_empty) || init.is_none() && !p.rest().is_empty() {
        return None;
    }
    Some(Item { name, array, init: init.map(str::trim) })
}

/// The word after `#<directive>` on `line`; `None` for another line.
fn directive<'a>(line: &'a str, directive: &[&str]) -> Option<At<'a>> {
    let mut p = At::new(line, 0);
    p.space();
    if !p.eat(b'#') {
        return None;
    }
    p.space();
    for d in directive {
        if p.word() != *d || !p.space() {
            return None;
        }
    }
    Some(p)
}

fn named<'a>(line: &'a str, words: &[&str]) -> Option<(&'a str, &'a str)> {
    let mut p = directive(line, words)?;
    let name = p.word();
    (!name.is_empty()).then_some((name, p.rest()))
}

/// The macro `line` defines.
pub(super) fn defined(line: &str) -> Option<&str> {
    named(line, &["define"]).map(|n| n.0)
}

/// The macros `text` defines, in order, each once.
pub(super) fn defines(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for name in text.split('\n').filter_map(defined) {
        if !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// The macros that guard an include: `#ifndef X` with `#define X` on the line after.
pub(super) fn guards(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut last = None;
    for line in text.split('\n') {
        let name = defined(line);
        if name.is_some() && name == last {
            found.extend(name);
        }
        let ends = |rest: &str| rest.strip_suffix('\r').unwrap_or(rest).bytes().all(|b| b == b' ' || b == b'\t');
        last = named(line, &["ifndef"]).filter(|n| ends(n.1)).map(|n| n.0);
    }
    found
}

/// The images `text` declares on its `#pragma cx_image` lines.
pub(super) fn images(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').filter_map(|l| named(l, &["pragma", "cx_image"])).map(|n| n.0)
}

/// `text` without the lines that declare uniform `name`, which something else gives it.
pub(super) fn undeclared(text: &str, name: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let mut p = At::new(line, 0);
        p.space();
        let declares = p.word() == "uniform"
            && p.rest().split_once(';').is_some_and(|(d, _)| !d.contains('\n') && ac_has_ident(d.as_bytes(), name.as_bytes()));
        if !declares {
            out.push_str(line);
        }
    }
    out
}

/// `text` with every word `f` answers for replaced: `f` is given the word and the place after it, and says what stands
/// there instead and where the text goes on. The last word may be empty.
pub(super) fn reword<'t>(text: &'t str, mut f: impl FnMut(&'t str, At<'t>) -> Option<(&'t str, usize)>) -> String {
    let (mut out, mut p, mut kept) = (String::with_capacity(text.len()), At::new(text, 0), 0);
    while p.at < text.len() {
        p.skip(|b| !ac_is_ident_cont(b));
        let from = p.at;
        if let Some((new, end)) = f(p.word(), p) {
            out.push_str(&text[kept..from]);
            out.push_str(new);
            (p.at, kept) = (end, end);
        }
    }
    out.push_str(&text[kept..]);
    out
}

/// Every word of `text`.
pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii() && ac_is_ident_cont(c as u8))).filter(|w| !w.is_empty())
}
