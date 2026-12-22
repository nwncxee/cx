//! Include expansion and the library swap. A file composes others with `#include "other.glsl"` on a line of its own;
//! each is spliced between a [`LIB_MARK`] and an [`END_MARK`] line, and those brackets are what lets [`content`] put a
//! `.shd` library override in its place. Everything a content author can hand over is bounded: nesting by
//! [`MAX_DEPTH`], expansions and length by `cx_core::alloy::tails`' budget.

use alloc::format;
use alloc::string::String;

use super::Log;
use super::texts::embedded;
use crate::alloy::tails::{
    SHADER_MAX_EXPANDED_CHARS, SHADER_MAX_EXPANSIONS, shader_budget_take_chars, shader_budget_take_expansion,
    shader_parse_include_line,
};

/// Opens a spliced library: the line is this plus its resref.
pub const LIB_MARK: &str = "//@cx-lib ";
/// Closes a spliced library: the line is this plus its resref.
pub const END_MARK: &str = "//@cx-end ";
/// Include nesting cap. Four is the deepest chain that ships; the cap turns a cycle into a log line.
pub const MAX_DEPTH: u32 = 8;

const MAX_UNITS: usize = SHADER_MAX_EXPANDED_CHARS as usize;

/// The length of `s` in UTF-16 units, which the limits are stated in.
pub(super) fn units(s: &str) -> usize {
    if s.is_ascii() { s.len() } else { s.encode_utf16().count() }
}

/// What one stage may still expand.
#[derive(Default)]
struct Budget {
    expansions: i32,
    chars: i32,
    exceeded: bool,
}

impl Budget {
    fn take_expansion(&mut self) -> bool {
        let (next, ok) = shader_budget_take_expansion(self.expansions, self.exceeded);
        self.expansions = next;
        self.exceeded |= !ok;
        ok
    }

    fn take_chars(&mut self, n: usize) -> bool {
        let (next, ok) = shader_budget_take_chars(self.chars, i32::try_from(n).unwrap_or(-1), self.exceeded);
        self.chars = next;
        self.exceeded |= !ok;
        ok
    }
}

/// Text being built, its length kept in UTF-16 units and held to [`MAX_UNITS`].
#[derive(Default)]
struct Out {
    text: String,
    units: usize,
}

impl Out {
    /// Is there room for `more` units?
    fn room(&self, more: usize) -> bool {
        more <= MAX_UNITS && self.units <= MAX_UNITS - more
    }

    fn push(&mut self, s: &str) {
        self.text.push_str(s);
        self.units += units(s);
    }
}

/// One embedded stage or library with its includes spliced; empty, logged, for a name no file has. The program built
/// from an empty text fails to compile, which is the loud failure.
pub fn get(name: &str, log: &mut dyn Log) -> String {
    get_at(name, 0, &mut Budget::default(), log)
}

fn get_at(name: &str, depth: u32, budget: &mut Budget, log: &mut dyn Log) -> String {
    let Some(src) = embedded(name) else {
        log.info(&format!("ShaderSource: no embedded {name} -- whatever names it will not build"));
        return String::new();
    };
    expand_at(src, name, depth, budget, log)
}

/// A content override's text with its includes spliced as an embedded stage's are; `None`, logged, past the budget.
pub fn expand(src: &str, name: &str, log: &mut dyn Log) -> Option<String> {
    let mut budget = Budget::default();
    let out = expand_at(&strip_untrusted_marks(src), name, 0, &mut budget, log);
    if budget.exceeded {
        log.always(&format!(
            "ShaderSource: refused '{name}' -- exceeded expansion budget ({SHADER_MAX_EXPANSIONS} includes / \
             {SHADER_MAX_EXPANDED_CHARS} chars)"
        ));
        return None;
    }
    Some(out)
}

/// Content cannot forge a library's brackets: only an `#include` it carries makes them.
fn strip_untrusted_marks(src: &str) -> String {
    src.replace(LIB_MARK, "// cx-lib ").replace(END_MARK, "// cx-end ")
}

/// The file an `#include` line names. The whole line has to be the directive: the SMAA notice carries
/// `#include "SMAA.h"` inside a comment block, and a hosted stand-in the engine's `#include "inc_scriptable"`.
fn included(line: &str) -> Option<&str> {
    if line.len() > i32::MAX as usize {
        return None;
    }
    let b = shader_parse_include_line(line.as_bytes());
    if b.found == 0 {
        return None;
    }
    line.get(b.start as usize..(b.start + b.len) as usize)
}

fn expand_at(src: &str, name: &str, depth: u32, budget: &mut Budget, log: &mut dyn Log) -> String {
    if budget.exceeded {
        return String::new();
    }
    let deep = depth >= MAX_DEPTH;
    if deep {
        log.info(&format!(
            "ShaderSource: {name} is {MAX_DEPTH} includes deep -- a cycle? its own includes stand unexpanded"
        ));
    }
    if deep || !src.contains("#include \"") {
        return if budget.take_chars(units(src)) { src.into() } else { String::new() };
    }
    let mut out = Out { text: String::with_capacity(src.len()), units: 0 };
    let mut lines = src.split('\n').peekable();
    while let Some(line) = lines.next() {
        if let Some(inc) = included(line) {
            if !budget.take_expansion() {
                return String::new();
            }
            let body = get_at(inc, depth + 1, budget, log);
            if budget.exceeded {
                return String::new();
            }
            if !body.is_empty() {
                let lib = &inc[..inc.len() - ".glsl".len()];
                let close = if body.ends_with('\n') { "" } else { "\n" };
                let added = LIB_MARK.len() + END_MARK.len() + 2 * (units(lib) + 1) + units(&body) + close.len();
                if !out.room(added) {
                    budget.exceeded = true;
                    return String::new();
                }
                for part in [LIB_MARK, lib, "\n", &body, close, END_MARK, lib, "\n"] {
                    out.push(part);
                }
                continue;
            }
        }
        let feed = if lines.peek().is_some() { "\n" } else { "" };
        let added = units(line) + feed.len();
        if !budget.take_chars(added) || !out.room(added) {
            budget.exceeded = true;
            return String::new();
        }
        out.push(line);
        out.push(feed);
    }
    out.text
}

/// Does `src` carry a spliced library a content override could replace?
pub fn has_libs(src: &str) -> bool {
    src.contains(LIB_MARK)
}

/// `src` with every bracketed library `lookup` answers for (by resref) swapped in, an override's own includes expanded
/// and themselves overridable. `None` when `src` stands as it is: nothing was supplied, or, logged, the swaps ran past
/// the budget.
pub fn content(src: &str, lookup: &mut dyn FnMut(&str) -> Option<String>, log: &mut dyn Log) -> Option<String> {
    let mut budget = Budget::default();
    let out = content_at(src, lookup, 0, &mut budget, log);
    if budget.exceeded {
        log.always(&format!(
            "ShaderSource: content library override exceeded expansion budget ({SHADER_MAX_EXPANSIONS} expansions / \
             {SHADER_MAX_EXPANDED_CHARS} chars) -- keeping embedded stage"
        ));
        return None;
    }
    out
}

/// The next bracket at or after `pos`: its resref, where its body starts and ends, and where the text after it does.
fn bracket(src: &str, pos: usize) -> Option<(&str, usize, usize, usize)> {
    let at = pos + src[pos..].find(LIB_MARK)?;
    let eol = at + src[at..].find('\n')?;
    let lib = &src[at + LIB_MARK.len()..eol];
    let end = format!("{END_MARK}{lib}\n");
    let close = eol + src[eol..].find(end.as_str())?;
    // an empty body's end mark follows the open line's feed at once, so `close` is past `eol`
    Some((lib, eol + 1, close, close + end.len()))
}

fn content_at(
    src: &str,
    lookup: &mut dyn FnMut(&str) -> Option<String>,
    depth: u32,
    budget: &mut Budget,
    log: &mut dyn Log,
) -> Option<String> {
    if depth >= MAX_DEPTH || budget.exceeded {
        return None;
    }
    let mut out: Option<Out> = None;
    let (mut copied, mut pos) = (0, 0);
    while let Some((lib, start, close, after)) = bracket(src, pos) {
        pos = after;
        // every bracket is asked for, a leaf too, so an override that turned up since takes effect
        let over = lookup(lib);
        let held = &src[start..close];
        let body = match over {
            Some(text) => {
                if !budget.take_expansion() {
                    return None;
                }
                let text = strip_untrusted_marks(&text.replace("\r\n", "\n"));
                let text = expand_at(&text, &format!("{lib}.shd"), depth + 1, budget, log);
                if budget.exceeded {
                    return None;
                }
                content_at(&text, lookup, depth + 1, budget, log).unwrap_or(text)
            }
            None if !has_libs(held) => continue,
            None => match content_at(held, lookup, depth + 1, budget, log) {
                Some(swapped) => swapped,
                None if budget.exceeded => return None,
                None => continue,
            },
        };
        if budget.exceeded {
            return None;
        }
        let ahead = &src[copied..start];
        let feed = if body.ends_with('\n') { "" } else { "\n" };
        let end = &src[close..after];
        let sb = out.get_or_insert_default();
        if !sb.room(units(ahead) + units(&body) + feed.len() + units(end)) {
            budget.exceeded = true;
            return None;
        }
        for part in [ahead, &body, feed, end] {
            sb.push(part);
        }
        copied = after;
    }
    let mut out = out?;
    let tail = &src[copied..];
    if !out.room(units(tail)) {
        budget.exceeded = true;
        return None;
    }
    out.push(tail);
    Some(out.text)
}
