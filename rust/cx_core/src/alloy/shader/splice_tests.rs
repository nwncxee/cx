use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use super::overrides::{Lookup, Source};
use super::source::get;
use super::splice::{
    Ask, Gates, MAX_STAGE_CHARS, Spliced, chain_text, content_stage, engine_text, main_text, owned, splice,
    target_adapter,
};
use super::tokens::{Sizes, expand};

type Lines = Vec<(bool, String)>;

/// A chain holding a few stock files, those of them content's, and what the splice asked it for.
struct Fake {
    holds: Vec<(&'static str, String)>,
    content: Vec<&'static str>,
    gates: Gates,
    up: bool,
    quiet: bool,
    asked: Vec<String>,
}

fn chain(holds: &[(&'static str, &str)], content: &[&'static str]) -> Fake {
    Fake {
        holds: holds.iter().map(|(r, t)| (*r, t.to_string())).collect(),
        content: content.to_vec(),
        gates: Gates { bridge: true, host: true, stub: false },
        up: true,
        quiet: false,
        asked: Vec::new(),
    }
}

impl Fake {
    fn held(&self, resref: &str) -> Option<String> {
        self.holds.iter().find(|(r, _)| *r == resref).map(|(_, t)| t.clone())
    }
}

impl Source for Fake {
    fn shd(&mut self, resref: &str) -> Lookup {
        self.asked.push(format!("shd {resref}"));
        self.held(resref).map_or(Lookup::Absent, Lookup::Text)
    }

    fn hush(&mut self, quiet: bool) -> bool {
        core::mem::replace(&mut self.quiet, quiet)
    }

    fn up(&mut self) -> bool {
        self.up
    }

    fn engine(&mut self, resref: &str) -> Option<String> {
        self.asked.push(format!("{resref}{}", if self.quiet { " quietly" } else { "" }));
        self.held(resref)
    }

    fn from_content(&mut self, resref: &str) -> bool {
        self.content.contains(&resref)
    }

    fn gates(&mut self) -> Gates {
        self.gates
    }
}

const ALL: Ask = Ask { what: "test", quiet: false, from_content: true, host: true };

fn run(src: &str, ask: Ask, c: &mut Fake) -> (Option<Spliced>, Vec<String>) {
    let mut log = Lines::new();
    let out = splice(src, ask, c, &mut log);
    (out, log.into_iter().map(|(_, l)| l).collect())
}

fn text(src: &str, c: &mut Fake) -> String {
    run(src, ALL, c).0.expect("it has a region").text
}

const PLAIN: &str = "head\n// $VANILLA inc_a\nfloat A() { return 0.0; }\n// $VANILLA-END\ntail\n";
const FILE: &str = "float A() { return 1.0; }\n";

#[test]
fn a_text_without_a_region_stands() {
    let mut c = chain(&[], &[]);
    assert_eq!(run("void main() { }\n", ALL, &mut c).0, None);
    assert!(c.asked.is_empty());
}

#[test]
fn a_region_takes_the_file_and_keeps_its_marker() {
    let mut c = chain(&[("inc_a", FILE)], &[]);
    let (out, said) = run(PLAIN, ALL, &mut c);
    let want = "head\n// $VANILLA inc_a\nfloat A() { return 1.0; }\n// $VANILLA-END\ntail\n";
    assert_eq!(out, Some(Spliced { text: want.into(), ..Spliced::default() }));
    assert_eq!(said, ["test: inc_a.shd spliced from the resource chain (26 chars)"]);
    c.content.push("inc_a");
    assert!(run(PLAIN, ALL, &mut c).0.unwrap().content);
}

#[test]
fn an_absent_or_stale_file_keeps_the_stub_and_says_why() {
    let stub = Some(Spliced { text: PLAIN.into(), ..Spliced::default() });
    let tail = " -- compiling the fallback stub, so whatever it carried is off";
    for (c, ask, why) in [
        (chain(&[], &[]), ALL, "not in the resource chain"),
        (chain(&[("inc_a", FILE)], &[]), Ask { from_content: false, ..ALL }, ""),
    ] {
        let (mut c, want) = (c, if why.is_empty() { Vec::new() } else { [format!("test: inc_a.shd {why}{tail}")].to_vec() });
        assert_eq!(run(PLAIN, ask, &mut c), (stub_of(&stub), want));
    }
    let mut c = chain(&[("inc_a", FILE)], &["inc_a"]);
    c.gates.bridge = false;
    let (out, said) = run(PLAIN, ALL, &mut c);
    assert_eq!((out, c.asked.len()), (stub_of(&stub), 0));
    assert_eq!(said, [format!("test: inc_a.shd not asked for (alloy.vanillabridge=0){tail}")]);
    let mut c = chain(&[("inc_a", "float B() { return 1.0; }\n")], &[]);
    let (out, said) = run(PLAIN, ALL, &mut c);
    assert_eq!(out, stub_of(&stub));
    assert_eq!(said, ["test: inc_a.shd from the resource chain does not define A -- a stale copy? compiling the stub for this region"]);
}

fn stub_of(s: &Option<Spliced>) -> Option<Spliced> {
    s.as_ref().map(|s| Spliced { text: s.text.clone(), content: s.content, ..Spliced::default() })
}

#[test]
fn includes_resolve_once_and_the_environments_own_are_dropped() {
    let file = "#include \"inc_common\"\n#include \"inc_b\"\n#include \"inc_b\"\n#include <odd>\n#include \"inc_none\"\nfloat A() { return 1.0; }";
    let mut c = chain(&[("inc_a", file), ("inc_b", "b\n"), ("inc_common", "never")], &["inc_b"]);
    let out = run(PLAIN, ALL, &mut c).0.unwrap();
    assert_eq!(out.text, "head\n// $VANILLA inc_a\nb\n\nfloat A() { return 1.0; }\n// $VANILLA-END\ntail\n");
    assert!(out.content, "an included file of content's counts");
    assert_eq!(c.asked, ["inc_a", "inc_b quietly", "inc_none quietly"]);
}

#[test]
fn a_file_an_earlier_region_included_is_not_defined_twice() {
    let two = "// $VANILLA inc_a\nfloat A() { return 0.0; }\n// $VANILLA-END\n// $VANILLA inc_b\nstub\n// $VANILLA-END\n";
    let mut c = chain(&[("inc_a", "#include \"inc_b\"\nfloat A() { return 1.0; }"), ("inc_b", "b")], &[]);
    assert_eq!(text(two, &mut c), "// $VANILLA inc_a\nb\nfloat A() { return 1.0; }\n// $VANILLA-END\n// $VANILLA inc_b\n// $VANILLA-END\n");
    let skipped = ["// $VANILLA-SKIP x inc_b\r\n", two].concat();
    assert!(!text(&skipped, &mut c).contains("\nb\n"), "a skipped include is not followed");
}

#[test]
fn nesting_counts_and_length_are_bounded() {
    let mut c = chain(&[], &[]);
    let names: Vec<&'static str> = (0..70).map(|i| &*Box::leak(format!("n{i}").into_boxed_str())).collect();
    for (i, n) in names.iter().enumerate().take(12) {
        c.holds.push((n, format!("#include \"n{}\"\n", i + 1)));
    }
    c.holds.push(("inc_a", "#include \"n0\"\nfloat A() { return 1.0; }".into()));
    let said = run(PLAIN, ALL, &mut c).1;
    assert_eq!(said[0], "test: n8 is included 8 deep -- dropped");
    let wide: String = names.iter().map(|n| format!("#include \"{n}\"\n")).collect();
    let mut c = chain(&[("inc_a", &(wide + FILE))], &[]);
    let said = run(PLAIN, ALL, &mut c).1;
    assert_eq!(said[0], "test: include cap 64 reached -- n64 dropped");
    let long = [FILE, &"x".repeat(MAX_STAGE_CHARS)].concat();
    let mut c = chain(&[("inc_a", &long)], &[]);
    let said = run(PLAIN, ALL, &mut c).1;
    assert_eq!(said[0], format!("VanillaShader: inc_a.shd is {} characters with its includes, over the 524288 a stage may be -- not read", long.len()));
}

const OVER: &str = "// $VANILLA-OVERRIDE inc_target\nours\n// $VANILLA-END\n";
const STOCK: &str = "void ApplyTargetGroundHighlighting(inout vec4 c)\n{\n}\n";

#[test]
fn an_override_region_is_content_alone() {
    let mut c = chain(&[("inc_target", STOCK)], &[]);
    let (out, said) = run(OVER, ALL, &mut c);
    assert_eq!(out.unwrap().text, OVER);
    assert_eq!(said, ["test: inc_target.shd is the game's own copy -- compiling Alloy's"]);
    c.content.push("inc_target");
    let t = text(OVER, &mut c);
    assert!(t.contains(STOCK) && t.contains("float CxTargetStrength() { return 1.0; }\n") && !t.contains("ours"));
    c.gates.stub = true;
    let (out, said) = run(OVER, ALL, &mut c);
    assert_eq!(out.unwrap().text, OVER);
    assert!(said[0].contains("is off until the module changes"));
    let other = OVER.replace("inc_target", "inc_other");
    let mut c = chain(&[("inc_other", STOCK)], &["inc_other"]);
    assert_eq!(text(&other, &mut c), other, "no other file has an adapter");
}

/// Cormyr's `inc_target` draws its area markers out of a file that includes the engine's `inc_framebuffer`, whose names no
/// lit stage has: spliced, it cost the whole copy.
#[test]
fn the_lit_environment_stands_in_for_the_framebuffer_reads() {
    let src = [get("cx_vanenv_f.glsl", &mut Lines::new()).as_str(), "\n", OVER].concat();
    let target = ["#include \"inc_markers\"\n", STOCK].concat();
    let markers = "#ifndef INC_FRAMEBUFFER\n#include \"inc_framebuffer\"\n#endif\nvoid Markers(inout vec4 c) { }\n";
    let mut c = chain(&[("inc_target", &target), ("inc_markers", markers), ("inc_framebuffer", "uniform sampler2D texFBColor;\n")], &["inc_target"]);
    let t = text(&src, &mut c);
    assert!(t.contains("void Markers(") && t.contains(STOCK), "the copy and its own file are in");
    assert!(!t.contains("texFBColor") && !c.asked.iter().any(|a| a.starts_with("inc_framebuffer")), "{:?}", c.asked);
}

const HALF: &str = "#include \"inc_standard\"\n#include \"s\"\nuniform float fGain;\nvoid main()\n{\n    ApplyStandardShader();\n    vPosView.x += fGain;\n}\n";

#[test]
fn a_content_region_is_the_stage_translated() {
    let src = "// $VANILLA-SKIP s\nahead\n// $VANILLA-CONTENT f v\nstub\n// $VANILLA-END\n// $VANILLA-SKY-VS v2 f2\nstub\n// $VANILLA-END\n";
    let (n, turn) = (HALF.len(), HALF.replace("fGain", "fTurn"));
    let mut c = chain(&[("f", HALF), ("v", HALF), ("v2", &turn), ("s", "SKIPPED")], &[]);
    let (out, said) = run(src, ALL, &mut c);
    let out = out.unwrap();
    assert!(!out.text.contains("stub") && !out.text.contains("SKIPPED"), "a file an earlier region had stands for nothing");
    assert!(out.text.contains("---- content stage f\n") && out.text.contains("---- content vertex stage v2\n"));
    let names: Vec<_> = out.halves.iter().map(|h| (h.params.len(), h.params[0].name.as_str(), h.host.len(), &h.refused)).collect();
    assert_eq!(names, [(1, "fGain", 0, &None), (1, "fTurn", 0, &None)], "what each became, its text gone into the stage");
    assert_eq!(said, [format!("test: f.shd translated as a content stage from the resource chain ({n} chars)"),
                      format!("test: v2.shd translated as a sky stage from the resource chain ({n} chars)")]);
    c.gates.host = false;
    let (out, said) = run(src, ALL, &mut c);
    assert!(out.unwrap().text.contains("// $VANILLA-CONTENT f v\nstub\n"));
    assert!(said[0].starts_with("test: f.shd not translated (alloy.hostfs=0)"));
    c.gates.host = true;
    let said = run(src, Ask { host: false, ..ALL }, &mut c).1;
    assert!(said[0].starts_with("test: f.shd not translated on this retry"));
    let mut c = chain(&[("refused", "x")], &[]);
    let src = "// $VANILLA-CONTENT refused v\nstub\n// $VANILLA-END\n";
    let (out, said) = run(src, ALL, &mut c);
    let out = out.unwrap();
    let why = out.halves[0].refused.as_deref().expect("it has no main");
    assert_eq!((out.text.as_str(), said), (src, vec![format!("test: refused.shd cannot run under Alloy -- {why}")]));
}

#[test]
fn a_whole_stage_runs_as_a_function_and_reads_gls_depth() {
    let src = "vec4 CxVanOut;\n// $VANILLA-MAIN fs\nvoid CxVanMain() { }\n// $VANILLA-END\n";
    let mut c = chain(&[("fs", "void main() { gl_FragColor = vec4(gl_FragCoord.z); }")], &[]);
    let t = text(src, &mut c);
    assert!(t.contains("void CxVanMain() { CxVanOut = vec4(cxGlFragZ); }"), "{t}");
    let mut c = chain(&[("fs", "float f;")], &[]);
    let (out, said) = run(src, ALL, &mut c);
    assert_eq!(out.unwrap().text, src);
    assert_eq!(said, ["test: fs.shd from the resource chain has no main() to run -- compiling the stub for this region"]);
    assert_eq!(main_text("float f;", "fs", ALL, "", &mut c, &mut Lines::new()), None);
}

#[test]
fn cxs_own_stages_answer_from_the_embedded_text() {
    assert!(owned("cx_skyengine") && owned("CX_SE_LIB") && !owned("cx_sky_fs") && !owned("sky_fs") && !owned("cx_sky") && !owned(""));
    let mut log = Lines::new();
    let mut c = chain(&[], &[]);
    c.gates.bridge = false;
    let own = chain_text("cx_skyengine", &mut c, &mut log).expect("embedded");
    assert_eq!(c.asked, ["shd cx_skyengine"], "a .shd of the name would win");
    c.holds.push(("cx_skyengine", "mine".into()));
    assert_eq!(chain_text("cx_skyengine", &mut c, &mut log).as_deref(), Some("mine"));
    c.up = false;
    assert_eq!(chain_text("cx_skyengine", &mut c, &mut log), Some(own));
    assert_eq!((chain_text("inc_a", &mut c, &mut log), content_stage("cx_skyengine", "t", false, &mut c, &mut log)), (None, None));
    assert_eq!(chain_text("cx_se_nosuchpass", &mut c, &mut log), None);
}

#[test]
fn a_reader_outside_the_splice_gets_the_file() {
    let mut log = Lines::new();
    let mut c = chain(&[("fs", "#include \"inc_common\"\n#include \"inc_standard\"\nx"), ("inc_common", "c"), ("inc_standard", "s"), ("a_name_past_sixteen", "x")], &[]);
    assert_eq!(content_stage("fs", "t", false, &mut c, &mut log).as_deref(), Some("c\ns\nx\n"), "nothing is supplied or substituted");
    assert_eq!(engine_text("a_name_past_sixteen", true, &mut c, &mut log), None);
    assert!(!c.quiet, "what was hushed is let out again");
}

/// The (content, `inc_standard`) pairs `TargetOverride.SelfCheck` holds the adapter to are checked there.
#[test]
fn the_adapter_follows_the_entry_point_the_engines_stage_calls() {
    let split = "float GetTargetGroundHighlightStrength()\n{ return 0.0; }\nvoid ApplyTargetGroundHighlight(inout vec4 c, float s)\n{\n}\n";
    let calls_split = "void main() { float t = GetTargetGroundHighlightStrength(); ApplyTargetGroundHighlight(FragmentColor, t); }\n";
    assert!(target_adapter(STOCK, None).unwrap().contains("ApplyTargetGroundHighlighting(c);"));
    assert!(target_adapter(split, Some(calls_split)).unwrap().contains("ApplyTargetGroundHighlight(c, s);"));
    assert_eq!((target_adapter(STOCK, Some(calls_split)), target_adapter("", None)), (None, None));
}

#[test]
fn tokens_expand_to_the_sizes() {
    let s = Sizes { cluster_cap: 64, sort_cap: 32, dyn_spheres: 8, cubes: 63, group: 65, aa: 3, ..Sizes::new() };
    assert_eq!(expand("$CAP$ $SORT$ $DYNSPH$ $CUBES$ $GROUP$ $SRGB$ $AA$ $POSTMASK$ $SQM$ $CAP$ $X$", &s), "64 32 8 63 65 2.2 3 -1 -1 64 $X$");
    assert_eq!(expand("none", &s), "none");
}
