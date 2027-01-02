//! A content stage, the `customShaderVS` or `customShaderFS` a `.mtr` names, rewritten to run inside a program of Alloy's:
//! the vertex half over Alloy's own vertex outputs, the fragment half as the surface body and its edits after
//! `ApplyStandardShader` on the lit colour ([`translate`]). Text to text over a reader of the resource chain. What a stage
//! compiles in is `cx_content_v.glsl`, `cx_content_f.glsl` or, for a sky, `cx_skyenv_f.glsl`.
//!
//! The text is a server's, so nothing about it is taken for granted: every scan is linear or bounded, and what cannot run is
//! refused by a value ([`Half::refused`]).

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::take;

use super::Log;
use super::overrides::{Source, swap};
use super::scan::{self, Item};
use super::source::{END_MARK, LIB_MARK, get, units};
use super::splice::{MAX_STAGE_CHARS, RESREF_CHARS, Region, chain_text};
use crate::alloy::core::content_stage::{
    ac_alloy_branch, ac_brace_delta, ac_defined_cx_mask, ac_has_ident, ac_include_allowed, ac_indexed_rewrite,
    ac_own_copies, ac_split_main, ac_stage_branch, ac_stage_facts, ac_strip_comments_to_space, ac_strip_directives,
    ac_strip_line_comments, ac_to_working_colour, ac_used_cx_mask, parse_cond_line,
};
use crate::alloy::db::kind;
use crate::alloy::core::types::{AC_MAX_LANES, BuildVersion, CX_CAPS, CX_DEF_SELFILLUM, CxCap, MAIN_OUT, StageFacts};
use crate::alloy::core::vanilla_shader::{ac_gl_depth, ac_has_main_out, ac_parse_include_line};

/// How the engine's upload feeds a content uniform from a `.mtr` `parameter` line, numbered as the shim's
/// `ContentStage.ParamKind`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A one-value `parameter float` line.
    Float,
    /// A `parameter int` line.
    Int,
    /// Either of the two scalar uploads.
    Bool,
    /// A two-to-four-value `parameter float` line.
    Vec4,
}

impl Kind {
    pub const fn of(n: u8) -> Option<Self> {
        match n {
            0 => Some(Self::Float),
            1 => Some(Self::Int),
            2 => Some(Self::Bool),
            3 => Some(Self::Vec4),
            _ => None,
        }
    }
}

/// A content uniform the content table feeds. A name both halves declare is one uniform in the engine's program, so it is
/// one lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub kind: Kind,
    /// Its lane in the row.
    pub lane: u32,
}

/// Lanes a sky pair's parameters may take in its `cxSkyP*` and `cxSkyOn*` uniforms (the shim's `ContentStage.SkyMaxLanes`).
/// A material pair may take [`AC_MAX_LANES`].
pub const SKY_LANES: usize = 64;

/// What a translation made. With [`Self::refused`] the stage cannot run and the rest means nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Half {
    /// The region's text.
    pub host: String,
    /// The pair's lanes so far: a vertex half's own, a fragment half's on top of its vertex half's.
    pub params: Vec<Param>,
    /// The fragment half discards or writes its own coverage: its depth is then the stage's, not the cutout test the depth
    /// prepass makes.
    pub cuts: bool,
    /// It reads the engine's PLT scheme feed, so its records carry the wearer's palette rows.
    pub reads_plt: bool,
    /// It reads the engine's per-light arrays, which are filled per fragment from the light clusters: only the forward
    /// program walks those.
    pub reads_lights: bool,
    /// The fragment half runs code on the lit colour: after its `ApplyStandardShader()`, or all of it for a stage that never
    /// calls it.
    pub post: bool,
    /// The post body only sets the alpha and cuts on it, so the deferred twin can run it ahead of the lights.
    pub alpha_post: bool,
    /// The post body overwrites the colour without reading the lit one, so the deferred twin can run it in place of the walk.
    pub unlit_post: bool,
    /// The post body writes the fragment's alpha, so a `Transparency 1` material blends off what the stage writes.
    pub sets_alpha: bool,
    /// The fragment half writes `gl_FragDepth`, in OpenGL's window depth.
    pub writes_depth: bool,
    /// The [`CX_CAPS`] the environment defines and the fragment half uses, a bit a row. Only then does its program set and read their globals, so an
    /// environment override that predates one compiles every stage that never uses it. Adding light after its own lighting
    /// call is the self-illumination's.
    pub caps: u32,
    /// The fragment half switches keyholing off: its parts never dissolve.
    pub no_keyhole: bool,
    /// The varyings a vertex half declares of its own, which the fragment half reads as written.
    pub outputs: Vec<String>,
    /// What the translation could only approximate, a clause each.
    pub notes: Vec<String>,
    /// Why the stage cannot run.
    pub refused: Option<String>,
}

impl Half {
    /// The [`CX_CAPS`] rows it uses.
    fn used(&self) -> impl Iterator<Item = &'static CxCap> + '_ {
        CX_CAPS.iter().enumerate().filter(|(i, _)| self.caps >> i & 1 != 0).map(|(_, c)| c)
    }

    /// The [kinds](kind) of layer of a pixel's own that it may write into the G-buffer, a bit for each.
    pub fn kinds(&self) -> u8 {
        self.used().fold(0, |all, c| all | kind::bit(c.kind))
    }

    /// The pair draws forward, with no deferred twin.
    pub fn forward_only(&self) -> bool {
        self.post && !self.alpha_post && !self.unlit_post || self.reads_lights || self.writes_depth
    }

    /// What the pair's log line says of its route.
    pub fn route(&self) -> String {
        let mut say = String::new();
        if self.post {
            say.push_str(match () {
                () if self.alpha_post => ", sets its alpha after the lighting call",
                () if self.unlit_post => ", replaces colour after the lighting call (unlit deferred)",
                () => ", edits on the lit colour (forward only)",
            });
        }
        if self.reads_lights {
            say.push_str(", lights itself (forward only)");
        }
        if self.writes_depth {
            say.push_str(", writes its own depth (forward only)");
        }
        say
    }

    fn refuse(why: String) -> Self {
        Self { refused: Some(why), ..Self::default() }
    }
}

/// A stage to translate.
#[derive(Clone, Copy)]
pub struct Stage<'a> {
    pub resref: &'a str,
    pub fragment: bool,
    /// The environment it compiles in.
    pub env: &'a str,
    /// The lit stage's own vanilla macros, put back after a material's fragment half; empty for any other.
    pub defs: &'a str,
    /// The program's text ahead of the region.
    pub ahead: &'a str,
    /// The client the stage is told it runs in.
    pub build: BuildVersion,
    /// A fragment half's vertex half, for its lanes and varyings.
    pub vertex: Option<&'a Half>,
    /// The pair's other half, or empty.
    pub partner: &'a str,
    pub sky: bool,
    /// The vertex half of a skinned model preview.
    pub model_view: bool,
}

/// Includes the environment stands in for, which are never followed: the engine's interface and every piece of the forward
/// pipeline `inc_standard` pulls in, which Alloy runs itself.
const DROPPED: [&str; 14] = [
    "inc_common",
    "inc_uniforms",
    "inc_target",
    "inc_lighting",
    "inc_material",
    "inc_keyhole",
    "inc_fog",
    "inc_transform",
    "inc_envmap",
    "inc_random",
    "inc_tonemap",
    "inc_debug",
    "inc_displacement",
    "inc_framebuffer",
];
const STANDARD: &str = "inc_standard";

/// Include nesting and count caps. The engine has neither, and no cycle guard; these turn a cycle into a refusal.
const MAX_DEPTH: usize = 8;
const MAX_INCLUDES: usize = 64;

/// What a fragment half's `main` is split into (`cx_core::alloy::core`'s splitter knows both names), a sky stage's is
/// renamed to, and a vertex half's.
const PRE_FN: &str = "CxContentMain";
const SKY_BODY_FN: &str = "CxSkyBody";
const VERTEX_FN: &str = "CxContentVertexMain";

/// Material terms the lit stage defines ahead of the region, and what each is after the stage has run without defining it.
/// They are undefined for the stage so that its `#ifndef` guards see them as `inc_material` would have it.
const MATERIAL_VALUES: [(&str, &str); 4] = [
    ("MATERIAL_ROUGHNESS_VALUE", "fRoughness"),
    ("MATERIAL_SPECULARITY_VALUE", "fSpecularity"),
    ("MATERIAL_METALLICNESS_VALUE", "fMetallicness"),
    ("MATERIAL_SPECULAR_COLOR_VALUE", "SpecularColor"),
];

/// The frame's uniforms every host sets by name, and the engine's scriptable ones: their declarations stay as written.
const FRAME_NAMES: [&str; 8] = ["cxFrame", "cxMain", "cxFresh", "cxInvVp", "cxPrevVp", "cxEye", "cxView", "cxOverlay"];

/// The prefix of a native stage's name, whose `#pragma cx_image` lines declare images Alloy binds by name.
pub const NATIVE: &str = "cx_";

/// The define an environment tests to leave its own copy of a function out, before the function's name.
const HAS: &str = "CX_CON_HAS_";

/// Reads `<name>.shd` as the engine writes it.
pub type Chain<'a> = dyn FnMut(&str) -> Option<String> + 'a;

/// A stage's includes, followed as the engine does: every one, with no dedupe, since the files' own guards do that. The
/// dropped pipeline is skipped and `inc_standard` is `standard`; inside it, whose includes are Alloy's, a miss is a skip.
struct Includes<'a> {
    standard: &'a str,
    stack: Vec<String>,
    count: usize,
}

impl Includes<'_> {
    fn follow(&mut self, text: &str, optional: bool, chain: &mut Chain) -> Result<String, String> {
        if !text.contains("#include") {
            return Ok(text.into());
        }
        let mut out = String::with_capacity(text.len());
        for line in text.split('\n') {
            let span = ac_parse_include_line(line.as_bytes());
            let name = line.get(span.name_start as usize..(span.name_start + span.name_len) as usize);
            let Some(name) = name.filter(|_| span.found != 0) else {
                out.push_str(line);
                out.push('\n');
                continue;
            };
            // the engine's scanner stops a name at the field's end
            let name = name.char_indices().nth(RESREF_CHARS).map_or(name, |(end, _)| &name[..end]);
            let key = name.to_lowercase();
            if DROPPED.contains(&key.as_str()) {
                continue;
            }
            let standard = key == STANDARD;
            let body = if standard { Some(self.standard.into()) } else { chain(name) };
            let Some(body) = body else {
                if optional {
                    continue;
                }
                return Err(format!("includes \"{name}\", which nothing in the resource chain supplies"));
            };
            let cycle = self.stack.contains(&key);
            if !ac_include_allowed(self.stack.len() - 1, self.count, cycle, MAX_DEPTH, MAX_INCLUDES) {
                return Err(format!(
                    "its includes nest past {MAX_DEPTH} deep, repeat, or number over {MAX_INCLUDES} (\"{name}\")"
                ));
            }
            self.count += 1;
            self.stack.push(key);
            let inner = self.follow(&body, optional || standard, chain);
            self.stack.pop();
            out.push_str(&inner?);
            out.push('\n');
            // over the cap already: the stage is refused on its length, so read no further includes
            if units(&out) > MAX_STAGE_CHARS {
                break;
            }
        }
        Ok(out)
    }
}

/// A parameter as a file-scope variable set before the stage runs, not a macro: a helper's parameter, a local or a field of
/// its name then hides it as GLSL says, where a macro would expand into a syntax error.
struct Var {
    ty: String,
    name: String,
    value: String,
}

/// The declarations' rewrite: what it is told, and what it finds.
struct Declared<'a> {
    fragment: bool,
    sky: bool,
    /// The program collects a sky stage's colour in an output of its own.
    main_out: bool,
    /// Every name the region already has a meaning for. A stage's own declaration of one is dropped, since it would redeclare
    /// what the environment maps it to.
    supplied: BTreeSet<String>,
    /// The vertex half's own varyings.
    from_vertex: Option<&'a [String]>,
    /// The uniforms the stage keeps as it wrote them, because Alloy sets them by name.
    own: BTreeSet<String>,
    params: Vec<Param>,
    vars: Vec<Var>,
    macros: Vec<String>,
    zeroed: Vec<String>,
    sky_lanes: BTreeSet<u32>,
    outputs: Vec<String>,
    notes: Vec<String>,
    refused: Option<String>,
}

fn arr<'a>(i: &Item<'a>) -> &'a str {
    i.array.unwrap_or("")
}

impl Declared<'_> {
    fn has(&self, name: &str) -> bool {
        self.supplied.contains(name)
    }

    /// Every file-scope declaration of `text` rewritten, and every uniform's, which GLSL forbids inside a function. Braces are
    /// counted across preprocessor branches, so one left open in an `#if` arm never hides the file scope after it.
    fn rewrite(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 1024);
        let (mut depth, mut block, mut branches) = (0, false, Vec::new());
        let mut lines = text.split('\n');
        while let Some(line) = lines.next() {
            let mut line = String::from(line);
            let mut code = ac_strip_line_comments(&line, &mut block);
            let trimmed = code.trim_start();
            if trimmed.starts_with('#') {
                match parse_cond_line(trimmed).map(|c| c.0) {
                    Some("if" | "ifdef" | "ifndef") => branches.push(depth),
                    Some("elif" | "else") => depth = branches.last().copied().unwrap_or(depth),
                    Some(_) => drop(branches.pop()),
                    None => {}
                }
                out.push_str(&line);
                out.push('\n');
                continue;
            }
            // a uniform declaration over several lines
            if scan::is_uniform(&code) && !code.contains([';', '{', '}']) {
                for next in lines.by_ref() {
                    let more = ac_strip_line_comments(next, &mut block);
                    let ends = more.contains(';');
                    for (to, part, feed) in [(&mut code, more.as_str(), ' '), (&mut line, next, '\n')] {
                        to.push(feed);
                        to.push_str(part);
                    }
                    if ends {
                        break;
                    }
                }
            }
            let new = if depth == 0 || scan::is_uniform(&code) { self.line(&code, &line, depth) } else { None };
            if self.refused.is_some() {
                return text.into();
            }
            out.push_str(new.as_deref().unwrap_or(&line));
            out.push('\n');
            depth = (depth + ac_brace_delta(code.as_bytes())).max(0);
        }
        if !self.zeroed.is_empty() {
            let names = self.zeroed.join(", ");
            self.notes.push(if self.fragment {
                format!("reads {names}, which its vertex half does not write -- held at zero")
            } else {
                format!("reads the attribute(s) {names}, which no arena stream carries -- held at zero")
            });
        }
        out
    }

    /// One line's replacement, `code` it without its comments; `None` to keep it.
    fn line(&mut self, code: &str, line: &str, depth: i32) -> Option<String> {
        let Some(parts) = statements(code) else {
            return if self.kept(code) { None } else { self.one(code, line) };
        };
        let mut each = Vec::with_capacity(parts.len());
        for s in parts {
            let open = (depth == 0 || scan::is_uniform(&s)) && !self.kept(&s);
            let new = if open { self.one(&s, &s) } else { None };
            each.push(new.unwrap_or(s));
        }
        Some(each.join("\n"))
    }

    /// Is `code` a uniform declaration that names one of the stage's own? Its type may be an image with qualifiers the rewrite
    /// does not read.
    fn kept(&self, code: &str) -> bool {
        scan::is_uniform(code) && scan::words(code).any(|w| self.own.contains(w))
    }

    /// One file-scope declaration's replacement; `None` to keep it.
    fn one(&mut self, code: &str, line: &str) -> Option<String> {
        if let Some((ty, list)) = scan::uniform(code) {
            return Some(scan::items(list).into_iter().map(|i| self.uniform(ty, i)).collect());
        }
        let Some(f) = scan::flow(code) else {
            let list = scan::indented_global(code)?;
            return scan::items(list).iter().any(|i| self.has(i.name)).then(String::new);
        };
        let items = scan::items(f.list);
        // a vertex half's `varying` is an output
        let output = f.word == "out" || f.word == "varying" && !self.fragment;
        if output && self.fragment {
            let [colour] = items[..] else { return self.refuse_output(f.ty, f.list) };
            if f.ty != "vec4" {
                return self.refuse_output(f.ty, f.list);
            }
            self.macros.push(colour.name.into());
            let to = if self.sky && self.main_out { MAIN_OUT } else { "FragmentColor" };
            return Some(format!("#define {} {to}", colour.name));
        }
        let mut out = String::new();
        if output {
            // a varying of its own reaches the fragment half by name; a stock one is a global here
            let keep: Vec<_> = items.iter().filter(|i| !self.has(i.name)).collect();
            for i in &keep {
                if !self.outputs.iter().any(|o| o == i.name) {
                    self.outputs.push(i.name.into());
                }
            }
            if keep.len() == items.len() {
                return Some(scan::reword(line, |w, p| (w == "varying").then_some(("out", p.at))));
            }
            for i in keep {
                out.push_str(&format!("{}out {} {}{};\n", f.qualifiers, f.ty, i.name, arr(i)));
            }
            return Some(out);
        }
        for i in &items {
            if self.from_vertex.is_some_and(|v| v.iter().any(|o| o == i.name)) {
                out.push_str(&format!("{}in {} {}{};\n", f.qualifiers, f.ty, i.name, arr(i)));
            } else if !self.has(i.name) {
                self.zeroed.push(i.name.into());
                out.push_str(&match i.array {
                    Some(a) => format!("{} {}{a};\n", f.ty, i.name),
                    None => format!("{ty} {} = {ty}(0);\n", i.name, ty = f.ty),
                });
            }
        }
        Some(out)
    }

    fn refuse_output(&mut self, ty: &str, list: &str) -> Option<String> {
        self.refused = Some(format!("declares a {ty} fragment output ({})", list.trim()));
        None
    }

    fn var(&mut self, ty: &str, name: &str, value: String) {
        if !self.vars.iter().any(|v| v.name == name) {
            self.vars.push(Var { ty: ty.into(), name: name.into(), value });
        }
    }

    /// One uniform's replacement. A name the environment supplies goes; a scalar or `vec4` the engine's upload can feed takes a
    /// lane, the one its vertex half took for a name both declare; a sampler is unit 0 or the probe; anything else is held at
    /// its default.
    fn uniform(&mut self, ty: &str, i: Item) -> String {
        let name = i.name;
        if self.has(name) {
            return String::new();
        }
        if fed_by_name(name) {
            let init = i.init.map_or(String::new(), |v| format!(" = {v}"));
            return format!("uniform {ty} {name}{}{init};\n", arr(&i));
        }
        if let Some(a) = i.array {
            self.notes.push(format!("declares the uniform array {name}, which no .mtr can feed -- held at zero"));
            return format!("{ty} {name}{a};\n");
        }
        if ty.starts_with("sampler") {
            let to = match (ty, self.fragment) {
                ("sampler2D", true) => "uTex",
                ("sampler2D", false) => "CxConUnit(0)",
                ("samplerCube", true) => "uProbe",
                _ => {
                    self.refused = Some(format!("declares a {ty} ({name}), which no material unit carries"));
                    return String::new();
                }
            };
            self.macros.push(name.into());
            return format!("#define {name} {to}\n");
        }
        let kind = match ty {
            "float" => Kind::Float,
            "int" => Kind::Int,
            "bool" => Kind::Bool,
            "vec4" => Kind::Vec4,
            _ => {
                self.notes.push(format!(
                    "declares the {ty} {name}, which the engine's .mtr upload (1 or 4 components) never fits -- held at its default"
                ));
                self.var(ty, name, default(ty, &i));
                return String::new();
            }
        };
        let lanes = if self.sky { SKY_LANES } else { AC_MAX_LANES };
        let lane = match self.params.iter().find(|p| p.name == name) {
            Some(p) => p.lane,
            None if self.params.len() >= lanes => {
                self.notes.push(format!("declares more than {lanes} parameters -- {name} is held at its default"));
                self.var(ty, name, default(ty, &i));
                return String::new();
            }
            None => {
                let lane = self.params.len() as u32;
                self.params.push(Param { name: name.into(), kind, lane });
                lane
            }
        };
        let (value, on) = if self.sky {
            self.sky_lanes.insert(lane);
            (format!("cxSkyP{lane}"), format!("(cxSkyOn{lane} != 0)"))
        } else {
            (format!("CxCp({lane})"), format!("CxCpOn({lane})"))
        };
        let value = match kind {
            Kind::Float => format!("{value}.x"),
            Kind::Int => format!("int({value}.x)"),
            Kind::Bool => format!("({value}.x != 0.0)"),
            Kind::Vec4 => value,
        };
        self.var(ty, name, format!("({on} ? {value} : {})", default(ty, &i)));
        String::new()
    }
}

fn default(ty: &str, i: &Item) -> String {
    i.init.map_or_else(|| format!("{ty}(0)"), |v| format!("({v})"))
}

/// The engine's scriptable globals (`inc_scriptable`), which Alloy uploads by name.
fn fed_by_name(name: &str) -> bool {
    let rest = name.strip_prefix("scriptable");
    let digits = rest.and_then(|r| ["Float", "Int", "Vec"].iter().find_map(|t| r.strip_prefix(t)));
    digits.is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// The declarations of a line that holds several, each with its semicolon; `None` for one of a single statement, or one with
/// a brace.
fn statements(code: &str) -> Option<Vec<String>> {
    if code.contains(['{', '}']) || !code.trim_end().ends_with(';') {
        return None;
    }
    let parts: Vec<_> = code.split(';').map(str::trim).filter(|p| !p.is_empty()).map(|p| format!("{p};")).collect();
    (parts.len() >= 2).then_some(parts)
}

/// Every name the environments define or declare, but for the guards of their helpers.
fn supplied(s: &Stage, vanilla: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for text in [s.env, s.defs, vanilla, s.ahead] {
        names.extend(scan::defines(text).into_iter().map(String::from));
        scan::globals(&ac_strip_comments_to_space(text), |n| {
            names.insert(n.into());
        });
    }
    names.retain(|n| !n.starts_with(HAS));
    names
}

/// The images `text` declares, when `resref` is a native stage's: each with its last frame's copy.
fn add_images(own: &mut BTreeSet<String>, resref: &str, text: &str) {
    if !resref.get(..NATIVE.len()).is_some_and(|p| p.eq_ignore_ascii_case(NATIVE)) {
        return;
    }
    for name in scan::images(text) {
        own.insert(name.into());
        own.insert(format!("{name}_prev"));
    }
}

/// The stage's reads of the diffuse unit and the resolved frame, which go through the environment's own.
fn own_reads(text: &str, writes_depth: bool) -> String {
    scan::reword(text, |word, mut p| {
        let table: &[(&str, &str)] = match word {
            "texture2D" | "texture" => &[("texUnit0", "CxTexUnit0("), ("texFBColor", "CxTexFBColor(")],
            "textureLod" => &[("texFBColor", "CxTexFBColorLod(")],
            "texelFetch" => &[("texFBColor", "CxTexFBColorFetch(")],
            "gl_FragDepth" if writes_depth => return Some(("cxContentFragDepth", p.at)),
            _ => return None,
        };
        p.gap();
        if !p.eat(b'(') {
            return None;
        }
        p.gap();
        let sampler = p.word();
        let to = table.iter().find(|t| t.0 == sampler)?.1;
        p.gap();
        if !p.eat(b',') {
            return None;
        }
        p.gap();
        Some((to, p.at))
    })
}

/// The map units a stage may cut on: the sampler, the flag that says a texture is bound to it, and the read that answers for
/// both. Units 7 to 10 hold palettes, which white would recolour.
const MASKS: [(&str, &str, &str); 5] = [
    ("texUnit1", "texture1Bound", "CxCutMap1("),
    ("texUnit2", "texture2Bound", "CxCutMap2("),
    ("texUnit3", "texture3Bound", "CxCutMap3("),
    ("texUnit4", "texture4Bound", "CxCutMap4("),
    ("texUnit5", "texture5Bound", "CxCutMap5("),
];

/// How far a texture read's arguments are followed: a server's text may leave every bracket open.
const MAX_ARGUMENTS: usize = 512;

/// The one-channel reads a stage that discards makes of a map without asking whether one is bound, through
/// [`mask_functions`]: a material may name a map no resource holds. A read of a colour stays as written. The engine leaves the
/// last draw's texture on such a unit (`GLRender::SetActiveTextureAndBind` @0x4c94d0 with texture 0 only clears the unit's
/// enabled bit), so what is cut there is chance; a constant black cuts it all.
fn mask_reads(text: &str, flat: &str) -> String {
    let has = |name: &str| ac_has_ident(flat.as_bytes(), name.as_bytes());
    if !has("discard") {
        return text.into();
    }
    scan::reword(text, |word, mut p| {
        if !matches!(word, "texture2D" | "texture") {
            return None;
        }
        p.gap();
        if !p.eat(b'(') {
            return None;
        }
        p.gap();
        let sampler = p.word();
        let mask = MASKS.iter().find(|m| m.0 == sampler && !has(m.1))?;
        p.gap();
        if !p.eat(b',') {
            return None;
        }
        p.gap();
        let read = (mask.2, p.at);
        (p.close(MAX_ARGUMENTS) && p.eat(b'.') && matches!(p.word(), "r" | "g" | "b" | "a" | "x" | "y" | "z" | "w")).then_some(read)
    })
}

/// The reads [`mask_reads`] left in `text`: the map, or white where none is bound, which cuts nothing. Unbound is a clear
/// flag over the one-texel stand-in, since an unlit part's record carries no flags. A maximum and not a branch, so the map's
/// level still comes from the screen's derivatives.
fn mask_functions(text: &str) -> String {
    let mut out = String::new();
    for (unit, bound, read) in MASKS.iter().filter(|m| ac_has_ident(text.as_bytes(), m.2.trim_end_matches('(').as_bytes())) {
        for (parameter, argument) in [("", ""), (", float bias", ", bias")] {
            out.push_str(&format!(
                "vec4 {read}vec2 uv{parameter}) {{ return max(texture({unit}, uv{argument}), vec4({bound} == 0 && textureSize({unit}, 0) == ivec2(1) ? 1.0 : 0.0)); }}\n"
            ));
        }
    }
    out
}

/// `text`'s `main`s under the name `to`, which is given with its brackets.
fn rename_main(text: &str, to: &str) -> String {
    scan::reword(text, |word, mut p| {
        if word != "void" || !p.gap() || p.word() != "main" {
            return None;
        }
        p.gap();
        if !p.eat(b'(') {
            return None;
        }
        p.gap();
        let mut inner = p;
        if inner.word() == "void" {
            p = inner;
            p.gap();
        }
        p.eat(b')').then_some((to, p.at))
    })
}

/// Stage `s`, whose text and includes `chain` reads.
pub fn translate(s: &Stage, chain: &mut Chain, log: &mut dyn Log) -> Half {
    let Some(stage) = chain(s.resref) else {
        return Half::refuse(format!("{}.shd is not in the resource chain", s.resref));
    };
    let standard = match (s.fragment, s.sky) {
        (true, true) => "cx_vanwhole_f.glsl",
        (true, false) => "cx_constd_f.glsl",
        _ => "cx_constd_v.glsl",
    };
    let standard = get(standard, log);
    let follow = |standard: &str, chain: &mut Chain| {
        Includes { standard, stack: [s.resref.to_lowercase()].into(), count: 0 }.follow(&stage, false, chain)
    };
    let text = match follow(&standard, chain) {
        Ok(t) => t,
        Err(why) => return Half::refuse(why),
    };
    let chars = units(&text);
    if chars > MAX_STAGE_CHARS {
        return Half::refuse(format!(
            "{}.shd resolves to {chars} characters with its includes, over the {MAX_STAGE_CHARS} a stage may be",
            s.resref
        ));
    }
    let mut text = ac_stage_branch(&ac_gl_depth(&ac_strip_directives(&text)), s.fragment);
    let cx = ac_defined_cx_mask([s.env, "\n", if s.defs.is_empty() { s.ahead } else { s.defs }].concat().as_bytes());
    // the stage's own text, the stand-in left out: what its facts are read off
    let flat = follow("", chain).unwrap_or_else(|_| text.clone());
    let mut flat = ac_stage_branch(&ac_strip_comments_to_space(&flat), s.fragment);
    if s.fragment {
        text = ac_alloy_branch(&text, cx);
        flat = ac_alloy_branch(&flat, cx);
    }
    let facts = ac_stage_facts(text.as_bytes(), flat.as_bytes(), s.fragment, s.sky);
    if facts.has_main == 0 {
        return Half::refuse(format!("{}.shd has no void main() to run", s.resref));
    }
    if facts.pass_builtins != 0 {
        return Half::refuse(format!("{}.shd names gl_Layer or gl_ViewportIndex, which are the pass's to set", s.resref));
    }
    let mut half = Half {
        reads_plt: facts.reads_plt != 0,
        reads_lights: facts.reads_lights != 0,
        cuts: facts.cuts != 0,
        no_keyhole: facts.no_keyhole != 0,
        caps: if s.fragment { cx & ac_used_cx_mask(flat.as_bytes(), s.env.as_bytes()) } else { 0 },
        writes_depth: facts.writes_depth != 0,
        ..Half::default()
    };

    let vanilla = if s.defs.is_empty() { String::new() } else { get("cx_vanenv_f.glsl", log) };
    let mut supplied = supplied(s, &vanilla);
    // a stock name the vertex half took for a varying of its own is that varying here
    let taken: Vec<_> = s.vertex.iter().flat_map(|v| &v.outputs).filter(|o| supplied.remove(*o)).collect();
    let surface = s.fragment && !s.sky;
    let main_out = s.fragment && s.sky && ac_has_main_out(s.ahead.as_bytes());
    let main = match (s.fragment, s.sky) {
        (true, true) => SKY_BODY_FN,
        (true, false) => PRE_FN,
        _ => VERTEX_FN,
    };
    text = rename_main(&text, &format!("void {main}()"));
    if s.fragment {
        text = ac_to_working_colour(&text, main_out.then_some(MAIN_OUT));
    }
    if surface {
        text = own_reads(&text, half.writes_depth);
    }
    let row = if s.fragment { "CxPltScheme(vDraw, " } else { "CxPltScheme(cxConDraw, " };
    text = ac_indexed_rewrite(&scan::undeclared(&text, "PLTscheme"), "PLTscheme", row);
    text = ac_indexed_rewrite(&scan::undeclared(&text, "m_bones"), "m_bones", "CxConBoneAt(");

    let mut own: BTreeSet<_> = FRAME_NAMES.map(String::from).into();
    add_images(&mut own, s.resref, &stage);
    if !s.partner.is_empty() {
        add_images(&mut own, s.partner, &chain(s.partner).unwrap_or_default());
    }
    let mut d = Declared {
        fragment: s.fragment,
        sky: s.sky,
        main_out,
        supplied,
        from_vertex: s.vertex.map(|v| &v.outputs[..]),
        own,
        params: s.vertex.map_or(Vec::new(), |v| v.params.clone()),
        vars: Vec::new(),
        macros: Vec::new(),
        zeroed: Vec::new(),
        sky_lanes: BTreeSet::new(),
        outputs: Vec::new(),
        notes: Vec::new(),
        refused: None,
    };
    text = d.rewrite(&text);
    (half.outputs, half.notes) = (take(&mut d.outputs), take(&mut d.notes));
    half.refused = d.refused.take();
    if half.refused.is_some() {
        return half;
    }
    half.params = take(&mut d.params);
    if surface {
        let split = ac_split_main(&text, half.reads_lights, half.writes_depth);
        half.refused = split.refused;
        if half.refused.is_some() {
            return half;
        }
        (half.post, half.alpha_post, half.unlit_post) = (split.post, split.alpha_post, split.unlit_post);
        half.sets_alpha = split.sets_alpha;
        half.cuts |= split.cuts;
        if split.self_illum {
            half.caps |= CX_DEF_SELFILLUM;
        }
        half.notes.extend(split.notes);
        // after the split, whose alpha-only test knows the engine's calls by name
        text = mask_reads(&split.text, &flat);
    }
    half.host = assemble(s, &half, &text, &d, &taken, &facts);
    half
}

/// Text put together a line or a phrase at a time.
#[derive(Default)]
struct Out(String);

impl Out {
    fn add(&mut self, parts: &[&str]) {
        parts.iter().for_each(|p| self.0.push_str(p));
    }

    fn undef(&mut self, name: &str) {
        self.add(&["#undef ", name, "\n"]);
    }

    /// `text` on lines of its own.
    fn lines(&mut self, text: &str) {
        self.add(&[text, if text.ends_with('\n') { "" } else { "\n" }]);
    }
}

/// The region's text: the environment, the stage in it, the wrapper that calls it, and every macro of theirs taken back.
fn assemble(s: &Stage, half: &Half, text: &str, d: &Declared, taken: &[&String], facts: &StageFacts) -> String {
    let vars = &d.vars;
    let surface = s.fragment && !s.sky;
    let text = ac_own_copies(text, s.ahead);
    // an include guard stays defined after the region: the lit stage may have spliced the same file first
    let guards = scan::guards(&text);
    let own: Vec<String> = scan::defines(&text).into_iter().filter(|n| !guards.contains(n)).map(String::from).collect();
    let mut stage = String::with_capacity(text.len() + 256);
    for line in text.split_inclusive('\n') {
        if let Some(name) = scan::defined(line).filter(|n| own.iter().any(|o| o == n)) {
            stage.push_str(&format!("#undef {name}\n"));
        }
        stage.push_str(line);
    }
    let bare = ac_strip_comments_to_space(&stage);
    let ahead = ac_strip_comments_to_space(s.ahead);
    let mut functions = scan::functions(&bare);
    // A stub of the environment's also gives way to a function an earlier region has defined, such as a server's inc_target.
    // The two colour conversions do not: the lit stage has their vec3 forms alone, and the environment adds the others.
    for f in scan::functions(&ahead) {
        if !matches!(f, "ApplyColorSpace" | "RevertColorSpace") && !functions.contains(&f) && s.env.contains(&[HAS, f].concat()) {
            functions.push(f);
        }
    }

    let mut o = Out(String::with_capacity(stage.len() + s.env.len() + 2048));
    o.add(&[if s.fragment { "// ---- content stage " } else { "// ---- content vertex stage " }, s.resref, "\n"]);
    o.0.push_str(&format!("#define BUILD_VERSION {}\n#define BUILD_REVISION {}\n", s.build.version, s.build.revision));
    if surface {
        o.0.push_str(&format!("#define CX_CONTENT_SLOT_MASK (~31 | {})\n", facts.map_slot_bits));
    }
    functions.iter().for_each(|f| o.add(&["#define ", HAS, f, "\n"]));
    o.lines(s.env);
    if surface {
        o.add(&[&mask_functions(&stage)]);
    }
    for l in &d.sky_lanes {
        o.0.push_str(&format!("uniform vec4 cxSkyP{l};\nuniform int cxSkyOn{l};\n"));
    }
    if surface && half.writes_depth {
        o.add(&["float cxContentFragDepth = -1.0;\n"]);
    }
    taken.iter().for_each(|n| o.undef(n));
    if surface {
        MATERIAL_VALUES.iter().for_each(|m| o.undef(m.0));
    }
    vars.iter().for_each(|v| o.add(&[&v.ty, " ", &v.name, ";\n"]));
    o.add(&[&stage, "\n"]);
    if !vars.is_empty() {
        o.add(&["void CxConInitParams()\n{\n"]);
        vars.iter().for_each(|v| o.add(&["    ", &v.name, " = ", &v.value, ";\n"]));
        o.add(&["}\n"]);
    }
    let init = if vars.is_empty() { "" } else { "    CxConInitParams();\n" };
    match (s.fragment, s.sky) {
        (true, true) => o.add(&["void CxVanMain()\n{\n", init, "    ", SKY_BODY_FN, "();\n}\n"]),
        (true, false) => surface_wrapper(&mut o, half, init),
        _ if s.model_view => o.add(&["void CxModelVertex() {\n", init, "    ", VERTEX_FN, "();\n}\n"]),
        _ => vertex_wrapper(&mut o, s.sky, init),
    }
    own.iter().for_each(|n| o.undef(n));
    scan::defines(s.env).into_iter().for_each(|n| o.undef(n));
    d.macros.iter().for_each(|n| o.undef(n));
    functions.iter().for_each(|f| o.add(&["#undef ", HAS, f, "\n"]));
    o.add(&["#undef BUILD_VERSION\n#undef BUILD_REVISION\n"]);
    if surface {
        MATERIAL_VALUES.iter().for_each(|m| o.undef(m.0));
        o.lines(s.defs);
        let routed = [
            (true, "PROGRAM"),
            (half.cuts || half.sets_alpha, "OWN_ALPHA"),
            (half.post, "POST"),
            (half.alpha_post, "ALPHA_POST"),
            (half.unlit_post, "UNLIT_POST"),
            (facts.env_stage != 0, "ENVMAP"),
        ];
        let routed = routed.into_iter().filter(|r| r.0).map(|r| r.1);
        for define in routed.chain(half.used().map(|c| c.define)).chain(half.writes_depth.then_some("FRAGDEPTH")) {
            o.add(&["#define CX_CONTENT_", define, " 1\n"]);
        }
        o.add(&["bool CxHostSurface(int feat)\n{\n    if (feat < CX_FEAT_CONTENT0) return false;\n    CxContentBody();\n    return true;\n}\n"]);
    }
    o.0
}

/// The body's vectors into view space, where a stage expects them, and back.
const TO_VIEW: &str = "    mat3 cxConViewR = mat3(m_view);
    vFragmentNormal = cxConViewR * vFragmentNormal;
    vSurfaceNormal = cxConViewR * vSurfaceNormal;
    vViewToSurface_n = cxConViewR * vViewToSurface_n;
";
const FROM_VIEW: &str = "    mat3 cxConViewInvR = mat3(m_view_inv);
    vFragmentNormal = cxConViewInvR * vFragmentNormal;
    vSurfaceNormal = cxConViewInvR * vSurfaceNormal;
    vViewToSurface_n = cxConViewInvR * vViewToSurface_n;
";

/// The surface body, which is the stage up to its `ApplyStandardShader()` with the material globals read back, and for one
/// that edits the lit colour the post body over that colour.
fn surface_wrapper(o: &mut Out, half: &Half, init: &str) {
    for (name, fallback) in MATERIAL_VALUES {
        o.add(&["#ifndef ", name, "\n#define ", name, " ", fallback, "\n#endif\n"]);
    }
    o.add(&["void CxContentBody()\n{\n    cxConUV = CxHostUV;\n    cxConRow = CxContentRow(vDraw);\n", init]);
    if half.writes_depth {
        o.add(&["    cxContentFragDepth = -1.0;\n"]);
    }
    if half.reads_lights {
        o.add(&["    CxConFillLights();\n"]);
    }
    half.used().filter(|c| !c.seed.is_empty()).for_each(|c| o.add(&["    ", c.seed, "\n"]));
    o.add(&["    fEnvMapLevel = CxHostMat.z;\n    fOcclusion = 1.0;\n", TO_VIEW, "    ", PRE_FN, "();\n", FROM_VIEW]);
    o.add(&[
        "    fSpecularity = MATERIAL_SPECULARITY_VALUE;\n    fRoughness = MATERIAL_ROUGHNESS_VALUE;\n",
        "    fMetallicness = MATERIAL_METALLICNESS_VALUE;\n    SpecularColor = MATERIAL_SPECULAR_COLOR_VALUE;\n}\n",
    ]);
    if !half.post {
        return;
    }
    // the engine hands the post body the colour ApplyStandardShader leaves: display space, and back again
    o.add(&["vec4 CxHostPost(vec4 c)\n{\n    FragmentColor = vec4(RevertColorSpace(c.rgb), c.a);\n", TO_VIEW]);
    o.add(&["    CxContentPost();\n", FROM_VIEW]);
    o.add(&["    return vec4(ApplyColorSpace(FragmentColor.rgb), FragmentColor.a);\n}\n"]);
}

/// The stock outputs seeded from Alloy's own, in view space (camera-centred world space for sky stages, captures and shadow
/// casters) and OpenGL clip z, the stage run, and what it left converted back into Alloy's world varyings and reversed-Z
/// clip space.
fn vertex_wrapper(o: &mut Out, sky: bool, init: &str) {
    const CENTRED: &str = "    cxConV = CxConView(-uEyePos);\n    cxConVInv = CxConView(uEyePos);\n";
    o.add(&["bool CxHostVertex(CxDraw d, int id, int bb)\n{\n"]);
    o.add(&["    cxConD = d;\n    cxConDraw = id;\n    cxConBone = bb;\n    cxConRow = CxContentRow(id);\n", init]);
    if sky {
        o.add(&[CENTRED]);
    } else {
        o.add(&["#if defined(CX_CAST) || defined(CX_CAST_LAYER)\n", CENTRED, "#else\n"]);
        o.add(&["    cxConV = uCapture == 0 ? uEngView : CxConView(-uEyePos);\n"]);
        o.add(&["    cxConVInv = uCapture == 0 ? uEngViewInv : CxConView(uEyePos);\n#endif\n"]);
    }
    o.add(&["    cxConVpGl = CxConUnfoldVp(cxVP);
    cxConMv = cxConV * d.model;
    cxConMvp = cxConVpGl * d.model;
    cxConProj = cxConVpGl * cxConVInv;
    vPosView = (cxConV * vec4(vWorld, 1.0)).xyz;
    vPosWorld = vWorld;
    vVertexNormal = mat3(cxConV) * vNrm;
    vVertexTangent = mat3(cxConV) * cxTanW;
    fTextureHandedness = aTangent.w;
    vVertexTexCoords = vUV;
#if !defined(CX_CAST) && !defined(CX_CAST_LAYER)
    float cxZBefore = gl_Position.z, cxWBefore = gl_Position.w;
    float cxGlZ = cxWBefore - 2.0 * cxZBefore;
    gl_Position.z = cxGlZ;
#endif
    "]);
    o.add(&[VERTEX_FN, "();
#if !defined(CX_CAST) && !defined(CX_CAST_LAYER)
    if (gl_Position.z != cxGlZ || gl_Position.w != cxWBefore)
        gl_Position.z = 0.5 * (gl_Position.w - gl_Position.z);
    else
        gl_Position.z = cxZBefore;
#endif
    vWorld = (cxConVInv * vec4(vPosView, 1.0)).xyz;
    vNrm = mat3(cxConVInv) * vVertexNormal;
    vec3 tanW = mat3(cxConVInv) * vVertexTangent;
    vec3 b = cross(vNrm, tanW) * fTextureHandedness;
    vTan = vec4(d.rot.x * tanW - d.rot.y * b, fTextureHandedness);
    vUV = vVertexTexCoords;
    vDepth = gl_Position.w;
    return true;
}
"]);
}

/// The library a content region replaces in a vertex stage and in a fragment one: a host that hosts nothing.
pub const VERTEX_LIB: &str = "cx_host_v";
pub const SURFACE_LIB: &str = "cx_host_f";

/// An environment as the chain would have it: a `.shd` of its name stands in for it like any other library.
fn environment(resref: &str, chain: &mut dyn Source, log: &mut dyn Log) -> String {
    let own = get(&format!("{resref}.glsl"), log);
    let marked = [LIB_MARK, resref, "\n", &own, END_MARK, resref, "\n"].concat();
    swap(&marked, chain, log).unwrap_or(marked)
}

fn env_of(fragment: bool, sky: bool, chain: &mut dyn Source, log: &mut dyn Log) -> String {
    let resref = match (fragment, sky) {
        (true, true) => "cx_skyenv_f",
        (true, false) => "cx_content_f",
        _ => "cx_content_v",
    };
    environment(resref, chain, log)
}

/// The lit stage's vanilla macros, which a material's fragment half is given back after its own.
fn vanilla_defs(log: &mut dyn Log) -> String {
    get("cx_vanenv_defs.glsl", log)
}

/// A vertex half as its own region translates it, for its fragment half's lanes and varyings: against the lit vertex stage's
/// text ahead of the region, since that decides the declarations it drops.
fn vertex_half(r: &Region, build: BuildVersion, chain: &mut dyn Source, log: &mut dyn Log) -> Half {
    let lit = get("cx_ownlit_v.glsl", log);
    let at = lit.find(&[LIB_MARK, VERTEX_LIB, "\n"].concat()).unwrap_or(lit.len());
    let env = env_of(false, r.sky, chain, log);
    let s = Stage {
        resref: r.vs,
        fragment: false,
        env: &env,
        defs: "",
        ahead: &lit[..at],
        build,
        vertex: None,
        partner: if r.sky { r.fs } else { "" },
        sky: r.sky,
        model_view: false,
    };
    read(&s, &[], chain, log)
}

/// [`translate`] over the resource chain, a file of `seen` standing for nothing: an earlier region has included it.
fn read(s: &Stage, seen: &[String], chain: &mut dyn Source, log: &mut dyn Log) -> Half {
    // the reader borrows the log too, and the translation itself has nothing to say but a file missing from the build
    let mut missing = Vec::new();
    let half = translate(
        s,
        &mut |name| {
            if seen.iter().any(|s| s.eq_ignore_ascii_case(name)) { Some(String::new()) } else { chain_text(name, chain, log) }
        },
        &mut missing,
    );
    missing.iter().for_each(|(_, line)| log.info(line));
    half
}

/// The half a region is of, translated; refused, it has been said unless `quiet`.
pub fn region(r: &Region, quiet: bool, chain: &mut dyn Source, log: &mut dyn Log) -> Half {
    let build = chain.build();
    let vertex = (r.fragment && !r.vs.is_empty()).then(|| vertex_half(r, build, chain, log));
    let env = env_of(r.fragment, r.sky, chain, log);
    let defs = if r.fragment && !r.sky { vanilla_defs(log) } else { String::new() };
    let (resref, partner) = if r.fragment { (r.fs, r.vs) } else { (r.vs, r.fs) };
    let s = Stage {
        resref,
        fragment: r.fragment,
        env: &env,
        defs: &defs,
        ahead: r.ahead,
        build,
        vertex: vertex.as_ref().filter(|v| v.refused.is_none()),
        partner,
        sky: r.sky,
        model_view: false,
    };
    let half = read(&s, r.seen, chain, log);
    if let Some(why) = half.refused.as_ref().filter(|_| !quiet) {
        log.info(&format!("{}: {resref}.shd cannot run under Alloy -- {why}", r.what));
    }
    half
}
