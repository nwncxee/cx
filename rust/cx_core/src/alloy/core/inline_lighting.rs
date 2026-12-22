//! A content stage that calls the engine's `ComputeLighting()` itself (`ContentStage`): does it only ADD to the
//! lit colour afterwards? Then what it adds is a self-illumination, which the deferred path can carry.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::content_stage::{
    ac_find_matching_brace, ac_has_ident, ac_is_ident_cont, ac_is_ident_start, calls_fragment_reader,
    collect_call_names, extract_fn_def_names, find_pre_fn_head, fragment_readers, parse_top_call,
    split_statements, top_level_functions, uses_target_ident,
};
use super::types::SHADOWED_NAME;

const LIGHTING_CALL: &str = "ComputeLighting";
const TO_DISPLAY: &str = "RevertColorSpace";
/// What the stock lighting call is followed by that `cx_content_f.glsl` makes nothing of: Alloy does it itself.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const NO_OPS: [&str; 3] = ["ApplyKeyhole", "ApplyFog", "ApplyDebugModeOutput"];
/// Nesting an `#if` expression may have before it counts as unknown.
const MAX_EXPR_DEPTH: usize = 32;

/// What a macro is where a directive reads it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Macro {
    Undefined,
    Value(i64),
    /// Defined, to something that is no integer.
    Opaque,
    Unknown,
}

/// The macros `cx_content_f.glsl` and `cx_vanenv_defs.glsl` decide ahead of a stage's own text. Any other one the
/// stage does not define is unknown. `tools/content_stage.py` checks this table against the two files.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const HOST: [(&str, Macro); 6] = [
    ("FRAGMENT_LIGHTING", Macro::Value(1)),
    ("GAMMA_CORRECTION", Macro::Value(1)),
    ("SHADER_TYPE", Macro::Value(2)),
    ("SHADER_DEBUG_MODE", Macro::Value(0)),
    ("LIGHTING", Macro::Value(0)),
    ("COLOR_CORRECTION_TYPE", Macro::Undefined),
];

/// Is a branch compiled?
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Tri {
    No,
    Maybe,
    Yes,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Tri {
    fn of(v: Option<i64>) -> Self {
        match v {
            None => Tri::Maybe,
            Some(0) => Tri::No,
            Some(_) => Tri::Yes,
        }
    }
    fn not(self) -> Self {
        match self {
            Tri::No => Tri::Yes,
            Tri::Maybe => Tri::Maybe,
            Tri::Yes => Tri::No,
        }
    }
    fn and(self, o: Self) -> Self {
        match (self, o) {
            (Tri::No, _) | (_, Tri::No) => Tri::No,
            (Tri::Yes, Tri::Yes) => Tri::Yes,
            _ => Tri::Maybe,
        }
    }
    fn or(self, o: Self) -> Self {
        self.not().and(o.not()).not()
    }
}

/// An `#if` expression over integers and macros. `None` is a value the text does not settle; `bad` is set by
/// anything it does not read, and the whole expression is then unknown.
#[cfg_attr(verus_keep_ghost, verifier::external)]
struct Expr<'a> {
    b: &'a [u8],
    at: usize,
    depth: usize,
    bad: bool,
    macros: &'a BTreeMap<String, Macro>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Expr<'_> {
    const OPS: [(&'static str, u8); 10] = [
        ("||", 1),
        ("&&", 2),
        ("==", 3),
        ("!=", 3),
        ("<=", 4),
        (">=", 4),
        ("<", 4),
        (">", 4),
        ("+", 5),
        ("-", 5),
    ];

    fn skip(&mut self) {
        while self.at < self.b.len() && self.b[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }

    fn eat(&mut self, s: &str) -> bool {
        self.skip();
        let hit = self.b[self.at..].starts_with(s.as_bytes());
        if hit {
            self.at += s.len();
        }
        hit
    }

    fn word(&mut self) -> String {
        self.skip();
        let s = self.at;
        while self.at < self.b.len() && ac_is_ident_cont(self.b[self.at]) {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.b[s..self.at]).into_owned()
    }

    fn binary(&mut self, min: u8) -> Option<i64> {
        self.depth += 1;
        if self.depth > MAX_EXPR_DEPTH {
            self.bad = true;
            return None;
        }
        let mut l = self.unary();
        while !self.bad {
            self.skip();
            let rest = &self.b[self.at..];
            let Some(&(op, level)) = Self::OPS.iter().find(|(o, _)| rest.starts_with(o.as_bytes())) else {
                break;
            };
            if level < min {
                break;
            }
            self.at += op.len();
            let r = self.binary(level + 1);
            l = Self::apply(op, l, r);
        }
        self.depth -= 1;
        l
    }

    fn apply(op: &str, l: Option<i64>, r: Option<i64>) -> Option<i64> {
        let tri = |t: Tri| match t {
            Tri::No => Some(0),
            Tri::Yes => Some(1),
            Tri::Maybe => None,
        };
        match op {
            "||" => return tri(Tri::of(l).or(Tri::of(r))),
            "&&" => return tri(Tri::of(l).and(Tri::of(r))),
            _ => {}
        }
        let (l, r) = (l?, r?);
        match op {
            "==" => Some(i64::from(l == r)),
            "!=" => Some(i64::from(l != r)),
            "<=" => Some(i64::from(l <= r)),
            ">=" => Some(i64::from(l >= r)),
            "<" => Some(i64::from(l < r)),
            ">" => Some(i64::from(l > r)),
            "+" => l.checked_add(r),
            _ => l.checked_sub(r),
        }
    }

    fn unary(&mut self) -> Option<i64> {
        self.skip();
        let Some(&c) = self.b.get(self.at) else {
            self.bad = true;
            return None;
        };
        if c == b'!' || c == b'-' || c == b'(' {
            self.at += 1;
            if c == b'(' {
                let v = self.binary(1);
                self.bad |= !self.eat(")");
                return v;
            }
            // the operators' own level: tighter than any binary one
            let v = self.binary(6);
            return if c == b'-' { v?.checked_neg() } else { v.map(|x| i64::from(x == 0)) };
        }
        if !ac_is_ident_cont(c) {
            self.bad = true;
            return None;
        }
        let w = self.word();
        if !ac_is_ident_start(c) {
            let v = w.parse::<i64>().ok();
            self.bad |= v.is_none();
            return v;
        }
        if w == "defined" {
            let paren = self.eat("(");
            let name = self.word();
            self.bad |= name.is_empty() || (paren && !self.eat(")"));
            return match self.macros.get(&name) {
                Some(Macro::Undefined) => Some(0),
                Some(Macro::Value(_) | Macro::Opaque) => Some(1),
                Some(Macro::Unknown) | None => None,
            };
        }
        match self.macros.get(&w) {
            Some(Macro::Undefined) => Some(0),
            Some(Macro::Value(v)) => Some(*v),
            Some(Macro::Opaque | Macro::Unknown) | None => None,
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eval(text: &str, macros: &BTreeMap<String, Macro>) -> Option<i64> {
    let mut e = Expr {
        b: text.as_bytes(),
        at: 0,
        depth: 0,
        bad: false,
        macros,
    };
    let v = e.binary(1);
    e.skip();
    if e.bad || e.at != e.b.len() { None } else { v }
}

/// A stage's text with its directives and the branches it compiles out blanked, at the same offsets.
#[cfg_attr(verus_keep_ghost, verifier::external)]
struct Compiled {
    /// What may be compiled: an unknown conditional keeps every branch.
    may: String,
    /// What surely is: an unknown conditional keeps none.
    sure: String,
    /// The `#define` lines that may take effect.
    defines: String,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn compile(blank: &str) -> Option<Compiled> {
    let mut macros: BTreeMap<String, Macro> = HOST.iter().map(|(n, m)| (n.to_string(), *m)).collect();
    // each open conditional: whether the text around it is compiled, and whether a branch of it was already taken
    let mut open: Vec<(Tri, Tri)> = Vec::new();
    let mut cur = Tri::Yes;
    let mut c = Compiled {
        may: String::with_capacity(blank.len()),
        sure: String::with_capacity(blank.len()),
        defines: String::new(),
    };
    let mut continued = false;
    for line in blank.split_inclusive('\n') {
        let body = line.trim_end();
        let directive = body.trim_start().strip_prefix('#');
        let part = continued || directive.is_some();
        for (out, keep) in [(&mut c.may, cur != Tri::No), (&mut c.sure, cur == Tri::Yes)] {
            if keep && !part {
                out.push_str(line);
            } else {
                out.extend(line.bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }));
            }
        }
        if !part {
            continue;
        }
        let was = continued;
        continued = body.ends_with('\\');
        if was {
            c.defines.push_str(line);
            continue;
        }
        let d = directive.unwrap_or("").trim_start();
        let word_end = d.bytes().position(|b| !ac_is_ident_cont(b)).unwrap_or(d.len());
        let (word, rest) = (&d[..word_end], d[word_end..].trim());
        let name_end = rest.bytes().position(|b| !ac_is_ident_cont(b)).unwrap_or(rest.len());
        let (name, value) = (&rest[..name_end], &rest[name_end..]);
        // a directive that runs on past its line is not read, so it settles nothing
        let known = |v: Option<i64>| if continued { Tri::Maybe } else { Tri::of(v) };
        match word {
            "if" | "ifdef" | "ifndef" => {
                let on = if word == "if" {
                    known(eval(rest, &macros))
                } else {
                    let has = match macros.get(name) {
                        Some(Macro::Undefined) => Tri::No,
                        Some(Macro::Value(_) | Macro::Opaque) => Tri::Yes,
                        Some(Macro::Unknown) | None => Tri::Maybe,
                    };
                    if word == "ifdef" { has } else { has.not() }
                };
                open.push((cur, on));
                cur = cur.and(on);
            }
            "elif" => {
                let on = known(eval(rest, &macros));
                let (around, taken) = open.last_mut()?;
                cur = around.and(taken.not()).and(on);
                *taken = taken.or(on);
            }
            "else" => {
                let (around, taken) = open.last_mut()?;
                cur = around.and(taken.not());
                *taken = Tri::Yes;
            }
            "endif" => cur = open.pop()?.0,
            "define" | "undef" if cur != Tri::No => {
                let to = if cur == Tri::Maybe {
                    Macro::Unknown
                } else if word == "undef" {
                    Macro::Undefined
                } else if continued || value.trim().is_empty() || value.starts_with('(') {
                    Macro::Opaque
                } else {
                    eval(value, &macros).map_or(Macro::Opaque, Macro::Value)
                };
                macros.insert(name.to_string(), to);
                c.defines.push_str(line);
            }
            _ => {}
        }
    }
    open.is_empty().then_some(c)
}

/// The statements of `body`, or none when text is left over after the last.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn statements(body: &str) -> Option<Vec<&str>> {
    let list = split_statements(body.as_bytes(), 0, body.len());
    let end = list.last().map_or(0, |&(_, e)| e);
    body[end..]
        .trim()
        .is_empty()
        .then(|| list.iter().map(|&(s, e)| body[s..e].trim()).collect())
}

/// Does the expression `e` (no spaces, inside a call's brackets) stay inside them and read nothing of the working
/// colour but its alpha, which the lights do not change?
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn unlit_expr(e: &str) -> bool {
    let mut depth = 0i32;
    for b in e.bytes() {
        depth += i32::from(b == b'(') - i32::from(b == b')');
        if depth < 0 {
            return false;
        }
    }
    e.split(SHADOWED_NAME).skip(1).all(|after| {
        after
            .strip_prefix(".a")
            .is_some_and(|r| !r.bytes().next().is_some_and(ac_is_ident_cont))
    })
}

/// Does one statement after the lighting call leave the lit colour as it was, but for light added to it while it is
/// linear? `display` is set by the one conversion out of linear.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn only_adds_stmt(st: &str, readers: &BTreeSet<String>, display: &mut bool) -> bool {
    if calls_fragment_reader(st, readers) {
        return false;
    }
    if !uses_target_ident(st, SHADOWED_NAME) {
        return true;
    }
    let s: String = st.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(s) = s.strip_suffix(';') else {
        return false;
    };
    if s == "FragmentColor=FragmentColor" {
        return true;
    }
    if s == "FragmentColor.rgb=RevertColorSpace(FragmentColor.rgb)"
        || s == "FragmentColor=RevertColorSpace(FragmentColor)"
    {
        return !core::mem::replace(display, true);
    }
    if let Some((name, arg)) = s.split_once('(') {
        if NO_OPS.contains(&name) {
            return arg == "FragmentColor)" || arg == "FragmentColor.rgb)";
        }
    }
    if let Some(e) = s.strip_prefix("FragmentColor.rgb+=") {
        return !*display && unlit_expr(e);
    }
    if let Some(e) = s
        .strip_prefix("FragmentColor=vec4(FragmentColor.rgb,")
        .and_then(|e| e.strip_suffix(')'))
    {
        return unlit_expr(e);
    }
    s.strip_prefix("FragmentColor.a=").is_some_and(unlit_expr)
}

/// Does the stage (`blank`, comments blanked) surely reach one `ComputeLighting(FragmentColor, n)`, in its `main` or in a
/// function `main` calls once, and then only add to the colour that leaves? Whatever it cannot settle is a no.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn only_adds_after_lighting(blank: &str) -> bool {
    let Some(c) = compile(blank) else {
        return false;
    };
    // a macro could hide any of these from the reading below
    let hidden = [SHADOWED_NAME, LIGHTING_CALL, TO_DISPLAY, "ApplyColorSpace", "return"];
    if hidden.iter().chain(&NO_OPS).any(|n| ac_has_ident(c.defines.as_bytes(), n.as_bytes())) {
        return false;
    }
    let own = extract_fn_def_names(&c.may);
    let host = [TO_DISPLAY, "ApplyColorSpace"];
    if own.iter().any(|n| host.contains(&n.as_str()) || NO_OPS.contains(&n.as_str())) {
        return false;
    }
    let named = |text: &str, name: &str| collect_call_names(text).iter().filter(|n| *n == name).count();
    if named(&c.may, LIGHTING_CALL) != 1 || named(&c.sure, LIGHTING_CALL) != 1 {
        return false;
    }
    let Some(open) = find_pre_fn_head(&c.may).and_then(|(_, e)| c.may[e..].find('{').map(|o| e + o)) else {
        return false;
    };
    let Some(close) = ac_find_matching_brace(c.may.as_bytes(), open) else {
        return false;
    };
    let main = &c.may[open + 1..close];
    let fns = top_level_functions(&c.may);
    let Some(main_stmts) = statements(main) else {
        return false;
    };
    let lights = |st: &str| {
        parse_top_call(st).is_some_and(|(n, args)| n == LIGHTING_CALL && args.len() == 2 && args[0] == SHADOWED_NAME)
    };
    let mut after: Vec<&str> = Vec::new();
    let mut bodies = alloc::vec![main];
    if let Some(at) = main_stmts.iter().position(|st| lights(st)) {
        after.extend(&main_stmts[at + 1..]);
    } else {
        let via = main_stmts.iter().enumerate().find_map(|(at, st)| {
            let (name, args) = parse_top_call(st)?;
            let [f] = fns.get(&name)?.as_slice() else {
                return None;
            };
            (named(&f.body, LIGHTING_CALL) == 1).then_some((at, name, args, f))
        });
        let Some((at, name, args, f)) = via else {
            return false;
        };
        // its definition and this one call, both surely compiled; a FragmentColor handed in could come back changed
        if named(&c.may, &name) != 2
            || named(&c.sure, &name) != 2
            || args.iter().any(|a| uses_target_ident(a, SHADOWED_NAME))
        {
            return false;
        }
        let Some(stmts) = statements(&f.body) else {
            return false;
        };
        let Some(call) = stmts.iter().position(|st| lights(st)) else {
            return false;
        };
        after.extend(&stmts[call + 1..]);
        after.extend(&main_stmts[at + 1..]);
        bodies.push(&f.body);
    }
    if bodies.iter().any(|b| ac_has_ident(b.as_bytes(), b"return")) {
        return false;
    }
    let readers = fragment_readers(&fns);
    let mut display = false;
    after.iter().all(|st| only_adds_stmt(st, &readers, &mut display)) && display
}
