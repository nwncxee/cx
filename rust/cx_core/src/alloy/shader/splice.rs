//! The vanilla splice: a stage names a content `.shd` between marker lines and the resource chain's own text goes in its
//! place, so shading a server has already customised is not written again here. A region nothing answers for keeps the
//! stub the stage wrote there. Text only: the chain answers through [`Source`]. A content or sky region is a stage
//! translated ([`content::region`]).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::Log;
use super::content::{self, Half};
use super::overrides::Source;
use super::source::{get, units};
use crate::alloy::core::types::{
    SPLICE_KIND_CONTENT, SPLICE_KIND_CONTENT_VS, SPLICE_KIND_MAIN, SPLICE_KIND_NONE, SPLICE_KIND_OVERRIDE,
    SPLICE_KIND_SKIP, SPLICE_KIND_SKY, SPLICE_KIND_SKY_VS,
};
use crate::alloy::core::vanilla_shader::{
    ac_gl_depth, ac_has_splice, ac_main_text_transform, ac_parse_include_line, ac_parse_splice_marker, ac_validate_stub,
};
use crate::alloy::scene::{TARGET_ADAPTER_SPLIT, TARGET_ADAPTER_STOCK, target_override_classify};

/// Ends a region.
const END: &str = "// $VANILLA-END";
/// Names includes the stage's own environment stands in for, which are never followed.
const SKIP: &str = "// $VANILLA-SKIP ";
/// The longest name a resource can be addressed by.
pub const RESREF_CHARS: usize = 16;
/// The most characters one content stage, or one file, may be. No shader a server ships comes near it, and the scans
/// that read the text are not all linear.
pub const MAX_STAGE_CHARS: usize = 1 << 19;
/// Include nesting and count limits of one compilation unit.
const MAX_DEPTH: usize = 8;
const MAX_INCLUDES: usize = 64;
/// Includes the environment supplies: the engine's whole uniform and varying interface, which would redeclare hundreds
/// of names against another vertex layout.
const SUPPLIED: [&str; 2] = ["inc_common", "inc_uniforms"];
/// The include the environment substitutes: the engine's forward pipeline, of which a hosted stage needs the two entry
/// points it calls around its own body.
const SUBSTITUTED: &str = "inc_standard";
/// The one resref an override region has an adapter for.
const TARGET: &str = "inc_target";
/// CX's own content stages, the sky engine and its libraries: they answer from the embedded text whatever the chain and
/// the bridge's settings say, and a `.shd` of the same name still overrides one.
const OWN_STAGE: &str = "cx_skyengine";
const OWN_LIBS: &str = "cx_se_";

/// What the splice may ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gates {
    /// The bridge is on (`alloy.vanillabridge`): off, the engine is asked for nothing.
    pub bridge: bool,
    /// Content regions are translated (`alloy.hostfs`).
    pub host: bool,
    /// Override regions keep their stub until the module changes: a content copy made a program fail to compile.
    pub stub: bool,
}

/// A region a content stage is translated into.
#[derive(Clone, Copy, Debug)]
pub struct Region<'a> {
    pub sky: bool,
    pub fragment: bool,
    /// The pair's halves; an empty one is the stock stage.
    pub vs: &'a str,
    pub fs: &'a str,
    /// The program, for the log.
    pub what: &'a str,
    /// Files earlier regions of this program included, which an include resolves to nothing for.
    pub seen: &'a [String],
    /// The program's text before the region.
    pub ahead: &'a str,
}

/// How [`splice`] is asked.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    /// The program, for the log.
    pub what: &'a str,
    pub quiet: bool,
    /// Ask the chain at all; CX's own stages answer either way.
    pub from_content: bool,
    /// Translate content regions; the plain ones splice either way.
    pub host: bool,
}

/// What [`splice`] made.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Spliced {
    pub text: String,
    /// Some spliced file is a server's or a player's, not the game's own copy.
    pub content: bool,
    /// What each content or sky region's stage became, a refused one too, in their order.
    pub halves: Vec<Half>,
}

/// Is `resref` one of CX's own content stages?
pub fn owned(resref: &str) -> bool {
    let b = resref.as_bytes();
    b.eq_ignore_ascii_case(OWN_STAGE.as_bytes())
        || b.get(..OWN_LIBS.len()).is_some_and(|p| p.eq_ignore_ascii_case(OWN_LIBS.as_bytes()))
}

struct Say<'a> {
    log: &'a mut dyn Log,
    quiet: bool,
}

impl Say<'_> {
    fn info(&mut self, line: &str) {
        if !self.quiet {
            self.log.info(line);
        }
    }

    fn capped(&mut self, text: String, resref: &str, what: &str) -> Option<String> {
        let n = units(&text);
        if n <= MAX_STAGE_CHARS {
            return Some(text);
        }
        self.info(&format!(
            "{what}: {resref}.shd is {n} characters with its includes, over the {MAX_STAGE_CHARS} a stage may be -- not read"
        ));
        None
    }
}

/// The engine's own text for `<resref>.shd`, held to [`MAX_STAGE_CHARS`]. `quiet` covers the chain's lines too.
pub fn engine_text(resref: &str, quiet: bool, chain: &mut dyn Source, log: &mut dyn Log) -> Option<String> {
    let was = chain.hush(quiet);
    let text = if owned(resref) {
        let over = if chain.up() { chain.shd(resref).text() } else { None };
        let text = over.filter(|t| !t.is_empty()).unwrap_or_else(|| get(&format!("{}.glsl", resref.to_ascii_lowercase()), log));
        Some(text).filter(|t| !t.is_empty())
    } else if units(resref) > RESREF_CHARS {
        None
    } else {
        chain.engine(resref)
    };
    chain.hush(was);
    Say { log, quiet }.capped(text?, resref, "VanillaShader")
}

/// [`engine_text`] for a reader outside the splice: `None` too when the bridge is off, which asks the engine for nothing.
pub fn chain_text(resref: &str, chain: &mut dyn Source, log: &mut dyn Log) -> Option<String> {
    if (chain.gates().bridge || owned(resref)) && units(resref) <= RESREF_CHARS {
        return engine_text(resref, true, chain, log);
    }
    None
}

/// A content stage's whole text with every include it names resolved, nothing supplied and nothing substituted: for a
/// program built the way the engine builds it. `None` when the bridge is off or the chain has no such file.
pub fn content_stage(resref: &str, what: &str, quiet: bool, chain: &mut dyn Source, log: &mut dyn Log) -> Option<String> {
    if !chain.gates().bridge {
        return None;
    }
    let text = engine_text(resref, quiet, chain, log)?;
    let text = Unit { what, quiet, seen: Vec::new(), content: false }.includes(text, 0, None, chain, log);
    Say { log, quiet }.capped(text, resref, what)
}

/// A content fragment stage rewritten to run whole as a function of an Alloy stage, whose text ahead of it is `env`.
/// `None`, logged, for one with no `main` or past the length limit.
pub fn main_text(
    stock: &str,
    resref: &str,
    ask: Ask,
    env: &str,
    chain: &mut dyn Source,
    log: &mut dyn Log,
) -> Option<String> {
    Unit { what: ask.what, quiet: ask.quiet, seen: Vec::new(), content: false }.whole(stock, resref, env, chain, log)
}

/// The two-line adapter between a content `inc_target.shd` and the strength and apply Alloy's lit stages call, by the
/// entry point the winning `inc_standard.shd` calls; `None` when `text` does not define that one.
pub fn target_adapter(text: &str, standard: Option<&str>) -> Option<&'static str> {
    match target_override_classify(text.as_bytes(), standard.map(str::as_bytes)) {
        TARGET_ADAPTER_SPLIT => Some(
            "float CxTargetStrength() { return GetTargetGroundHighlightStrength(); }\n\
             void CxTargetApply(inout vec4 c, float s) { ApplyTargetGroundHighlight(c, s); }\n",
        ),
        // CxTargetApply gets display colour, and the stock entry point runs on the working colour
        TARGET_ADAPTER_STOCK => Some(
            "float CxTargetStrength() { return 1.0; }\n\
             void CxTargetApply(inout vec4 c, float s) { c.rgb = ApplyColorSpace(c.rgb); \
             ApplyTargetGroundHighlighting(c); c.rgb = RevertColorSpace(c.rgb); }\n",
        ),
        _ => None,
    }
}

/// One compilation unit's splice: the files it has included are one list, since two regions pulling one file each would
/// declare it twice, which is a dead stage.
struct Unit<'a> {
    what: &'a str,
    quiet: bool,
    seen: Vec<String>,
    /// A spliced file is content's.
    content: bool,
}

impl Unit<'_> {
    fn has(&self, name: &str) -> bool {
        self.seen.iter().any(|s| s == name)
    }

    /// `text` with its own `#include` lines resolved against the chain, once each. One the chain does not answer for is
    /// dropped: the environment supplies it, or nothing does. `standard` stands in for `inc_standard`; without one
    /// nothing is supplied either.
    fn includes(
        &mut self,
        text: String,
        depth: usize,
        standard: Option<&str>,
        chain: &mut dyn Source,
        log: &mut dyn Log,
    ) -> String {
        if !text.contains("#include") {
            return text;
        }
        let what = self.what;
        let mut out = String::with_capacity(text.len());
        for line in text.split('\n') {
            let span = ac_parse_include_line(line.as_bytes());
            let name = line.get(span.name_start as usize..(span.name_start + span.name_len) as usize);
            let Some(name) = name.filter(|_| span.found != 0) else {
                if !line.trim_start().starts_with("#include") {
                    out.push_str(line);
                    out.push('\n');
                }
                continue;
            };
            if self.has(name) {
                continue;
            }
            let mut say = Say { log, quiet: self.quiet };
            if self.seen.len() >= MAX_INCLUDES {
                say.info(&format!("{what}: include cap {MAX_INCLUDES} reached -- {name} dropped"));
                continue;
            }
            if depth >= MAX_DEPTH {
                say.info(&format!("{what}: {name} is included {MAX_DEPTH} deep -- dropped"));
                continue;
            }
            if standard.is_some() && SUPPLIED.contains(&name) {
                continue;
            }
            self.seen.push(name.into());
            let stand_in = standard.filter(|_| name == SUBSTITUTED);
            let body = match stand_in {
                Some(s) => Some(s.to_string()),
                None if units(name) <= RESREF_CHARS => engine_text(name, true, chain, log),
                None => None,
            };
            let Some(body) = body else { continue };
            if stand_in.is_none() && chain.from_content(name) {
                self.content = true;
            }
            out.push_str(&self.includes(body, depth + 1, standard, chain, log));
            out.push('\n');
            // over the limit already: the caller refuses it on its length, so read no further includes
            if units(&out) > MAX_STAGE_CHARS {
                break;
            }
        }
        out
    }

    fn whole(&mut self, stock: &str, resref: &str, env: &str, chain: &mut dyn Source, log: &mut dyn Log) -> Option<String> {
        let standard = get("cx_vanwhole_f.glsl", log);
        let text = self.includes(stock.into(), 0, Some(&standard), chain, log);
        let mut say = Say { log, quiet: self.quiet };
        let text = say.capped(text, resref, self.what)?;
        let out = ac_main_text_transform(&text, stock, env);
        if out.is_none() {
            say.info(&format!(
                "{}: {resref}.shd from the resource chain has no main() to run -- compiling the stub for this region",
                self.what
            ));
        }
        out
    }

    /// A plain or override region's body: the file with its includes, held to what the stage calls.
    fn plain(
        &mut self,
        stock: String,
        resref: &str,
        stub: Option<&str>,
        chain: &mut dyn Source,
        log: &mut dyn Log,
    ) -> Option<String> {
        let what = self.what;
        let standard = get("cx_vanstd_f.glsl", log);
        let text = self.includes(stock, 0, Some(&standard), chain, log);
        let text = Say { log, quiet: self.quiet }.capped(text, resref, what)?;
        let Some(stub) = stub else {
            if resref != TARGET {
                return None;
            }
            let standard = engine_text(SUBSTITUTED, true, chain, log);
            let adapter = target_adapter(&text, standard.as_deref());
            if adapter.is_none() {
                Say { log, quiet: self.quiet }.info(&format!(
                    "{what}: {resref}.shd from content does not define the entry point inc_standard.shd calls -- compiling Alloy's"
                ));
            }
            return adapter.map(|a| [&text, "\n", a].concat());
        };
        // every function the stub defines is one the stage calls, so a stale copy that lacks one is caught here by name
        // and costs this region alone, not the program
        let Some(missing) = ac_validate_stub(&text, stub) else { return Some(text) };
        Say { log, quiet: self.quiet }.info(&format!(
            "{what}: {resref}.shd from the resource chain does not define {missing} -- a stale copy? compiling the stub for \
             this region"
        ));
        None
    }
}

/// `src` with every marked region replaced by the text of the file its marker names; `None` when it has none. Nothing
/// here fails a compile that a missing file would not already have failed.
pub fn splice(src: &str, ask: Ask, chain: &mut dyn Source, log: &mut dyn Log) -> Option<Spliced> {
    if u32::try_from(src.len()).is_err() || (!ac_has_splice(src.as_bytes()) && !src.contains(SKIP)) {
        return None;
    }
    let (what, quiet) = (ask.what, ask.quiet);
    let gates = chain.gates();
    let mut unit = Unit { what, quiet, seen: Vec::new(), content: false };
    let (mut out, mut halves) = (String::with_capacity(src.len()), Vec::new());
    let (mut cursor, mut scan) = (0, 0);
    loop {
        let m = ac_parse_splice_marker(src.as_bytes(), scan.min(src.len()));
        let (name_at, eol) = (m.name_at as usize, m.eol as usize);
        match m.kind {
            SPLICE_KIND_NONE => break,
            SPLICE_KIND_SKIP => {
                let names = src[name_at..eol].split([' ', '\t', '\r']).filter(|n| !n.is_empty());
                unit.seen.extend(names.map(String::from));
                scan = eol + 1;
                continue;
            }
            _ if m.has_end == 0 => break,
            _ => {}
        }
        let sky = matches!(m.kind, SPLICE_KIND_SKY | SPLICE_KIND_SKY_VS);
        let hosted = matches!(m.kind, SPLICE_KIND_CONTENT | SPLICE_KIND_CONTENT_VS);
        let fragment = matches!(m.kind, SPLICE_KIND_CONTENT | SPLICE_KIND_SKY);
        let (whole, over) = (m.kind == SPLICE_KIND_MAIN, m.kind == SPLICE_KIND_OVERRIDE);
        let name = |at: u32, len: u32| &src[at as usize..(at + len) as usize];
        let (resref, partner) = (name(m.resref_start, m.resref_len), name(m.partner_start, m.partner_len));
        let end = m.end_at as usize;
        let stub = &src[eol + 1..end];
        out.push_str(&src[cursor..=eol]); // the marker line stays: it names the source
        cursor = end;
        scan = end + END.len();
        if unit.has(resref) {
            // an earlier region included this file: its functions exist, and the stub would define them again
            continue;
        }
        let asked = owned(resref) || (ask.from_content && gates.bridge && ((ask.host && gates.host) || !hosted));
        let game = over && asked && !chain.from_content(resref);
        let held = over && asked && !game && gates.stub;
        let stock = if asked && !game && !held { engine_text(resref, quiet, chain, log) } else { None };
        let chars = stock.as_deref().map(units);
        let content_before = core::mem::replace(&mut unit.content, false);
        let body = stock.and_then(|stock| {
            if sky || hosted {
                let (vs, fs) = if fragment { (partner, resref) } else { (resref, partner) };
                let region = Region { sky, fragment, vs, fs, what, seen: &unit.seen, ahead: &out };
                let mut half = content::region(&region, quiet, chain, log);
                let body = half.refused.is_none().then(|| core::mem::take(&mut half.host));
                halves.push(half);
                return body;
            }
            let body = if whole {
                unit.whole(&stock, resref, &out, chain, log)
            } else {
                unit.plain(stock, resref, (!over).then_some(stub), chain, log)
            };
            body.map(|b| ac_gl_depth(&b))
        });
        let mut say = Say { log, quiet };
        if let Some(body) = body {
            unit.content = content_before || unit.content || chain.from_content(resref);
            unit.seen.push(resref.into());
            out.push_str(&body);
            let how = match () {
                () if sky => "translated as a sky stage",
                () if hosted => "translated as a content stage",
                () if whole => "run whole",
                () => "spliced",
            };
            say.info(&format!("{what}: {resref}.shd {how} from the resource chain ({} chars)", chars.unwrap_or(0)));
            continue;
        }
        unit.content = content_before;
        out.push_str(stub);
        if over {
            unit.seen.push(resref.into());
        }
        if game {
            say.info(&format!("{what}: {resref}.shd is the game's own copy -- compiling Alloy's"));
        } else if held {
            say.info(&format!(
                "{what}: {resref}.shd from content is off until the module changes -- a program it was spliced into did not \
                 compile, so this compiles Alloy's"
            ));
        } else if ask.from_content && chars.is_none() {
            let why = match () {
                () if !gates.bridge => "not asked for (alloy.vanillabridge=0)",
                () if asked => "not in the resource chain",
                () if !gates.host => "not translated (alloy.hostfs=0)",
                () => "not translated on this retry",
            };
            say.info(&format!("{what}: {resref}.shd {why} -- compiling the fallback stub, so whatever it carried is off"));
        }
    }
    out.push_str(&src[cursor..]);
    Some(Spliced { text: out, content: unit.content, halves })
}
