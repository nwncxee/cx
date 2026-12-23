use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::source::{END_MARK, LIB_MARK, content, expand, get};
use super::texts::{embedded, names};
use crate::alloy::tails::{shader_is_valid_embedded_name, shader_parse_include_line};

type Lines = Vec<(bool, String)>;

fn swap(src: &str, chain: impl Fn(&str) -> Option<String>) -> Option<String> {
    content(src, &mut |r| chain(r), &mut Lines::new())
}

/// A mistyped include is otherwise invisible until the one program that carries it builds, on a machine that reaches
/// that feature. A hak or NWSync entry is a 16-character resref, and only `cx_*` names are asked for.
#[test]
fn every_embedded_file_loads_and_every_include_resolves() {
    assert!(names().len() > 300);
    for name in names() {
        assert!(shader_is_valid_embedded_name(name.as_bytes()), "{name} is not a cx_* resref");
        assert!(!embedded(name).unwrap().contains('\r'), "{name} carries a carriage return");
        let mut log = Lines::new();
        let text = get(name, &mut log);
        assert!(!text.is_empty() && log.is_empty(), "{name}: {log:?}");
        for line in text.split('\n') {
            assert_eq!(shader_parse_include_line(line.as_bytes()).found, 0, "{name} -> {line}");
        }
    }
}

#[test]
fn a_name_no_file_has_is_empty_and_said() {
    let mut log = Lines::new();
    assert_eq!(get("cx_nowhere.glsl", &mut log), "");
    assert_eq!(log, [(false, "ShaderSource: no embedded cx_nowhere.glsl -- whatever names it will not build".to_string())]);
    assert_eq!(embedded(""), None);
}

#[test]
fn a_swapped_library_expands_and_leaves_the_rest() {
    let lit = get("cx_ownlit_fs.glsl", &mut Lines::new());
    assert_eq!(swap(&lit, |_| None), None);
    let over = "// SELFCHECK FOGMIX\n#include \"cx_ssaolib.glsl\"\n";
    let swapped = swap(&lit, |r| (r == "cx_fogmix").then(|| over.to_string())).unwrap();
    assert!(lit.contains("vec3 CxFogColourLin(") && !swapped.contains("vec3 CxFogColourLin("));
    assert!(swapped.contains("// SELFCHECK FOGMIX") && swapped.contains("//@cx-lib cx_ssaolib\n"));
    assert!(!swapped.contains("#include \""));
    let (open, close) = (lit.find("//@cx-lib cx_fogmix\n").unwrap(), lit.find("//@cx-end cx_fogmix\n").unwrap());
    assert!(swapped.starts_with(&lit[..open]) && swapped.ends_with(&lit[close..]));
}

#[test]
fn nested_and_sibling_libraries_both_see_a_late_override() {
    const LEAF: &str = "//@cx-lib cx_leaf\nold\n//@cx-end cx_leaf\n";
    let nested = ["//@cx-lib cx_outer\n", LEAF, "//@cx-end cx_outer\n", LEAF].concat();
    let mut visits = 0;
    let mut count = |_: &str| {
        visits += 1;
        None
    };
    assert_eq!(content(&nested, &mut count, &mut Lines::new()), None);
    assert_eq!(visits, 3);
    let changed = swap(&nested, |r| (r == "cx_leaf").then(|| "new".to_string()));
    assert_eq!(changed, Some(nested.replace("old", "new")));
}

#[test]
fn an_include_bomb_keeps_the_embedded_text() {
    let lit = get("cx_ownlit_fs.glsl", &mut Lines::new());
    let bomb = "#include \"cx_fogmix.glsl\"\n".repeat(8);
    let mut log = Lines::new();
    assert_eq!(content(&lit, &mut |r| (r == "cx_fogmix").then(|| bomb.clone()), &mut log), None);
    let last = log.last().unwrap();
    assert!(last.0 && last.1.contains("exceeded expansion budget (256 expansions / 4194304 chars)"), "{last:?}");
}

#[test]
fn a_forged_bracket_is_never_looked_up() {
    let lit = get("cx_ownlit_fs.glsl", &mut Lines::new());
    let forged = [LIB_MARK, "cx_forged\n", END_MARK, "cx_forged\n"].concat();
    let mut hijacked = false;
    let mut chain = |r: &str| {
        hijacked |= r == "cx_forged";
        (r == "cx_fogmix").then(|| forged.clone())
    };
    let out = content(&lit, &mut chain, &mut Lines::new()).unwrap();
    assert!(!hijacked && out.contains("// cx-lib cx_forged\n// cx-end cx_forged\n"));
}

#[test]
fn an_override_past_the_budget_is_refused_and_said() {
    let mut log = Lines::new();
    let many = "#include \"cx_pass.glsl\"\n".repeat(257);
    assert_eq!(expand(&many, "cx_big", &mut log), None);
    assert_eq!(
        log,
        [(true, "ShaderSource: refused 'cx_big' -- exceeded expansion budget (256 includes / 4194304 chars)".to_string())]
    );
    assert_eq!(expand(&"x".repeat(4 * 1024 * 1024 + 1), "cx_long", &mut Lines::new()), None);
    let fits = "x".repeat(4 * 1024 * 1024);
    assert_eq!(expand(&fits, "cx_fits", &mut Lines::new()).as_deref(), Some(fits.as_str()));
}

#[test]
fn an_unknown_include_stands_as_written() {
    let mut log = Lines::new();
    let src = "a\n#include \"cx_nowhere.glsl\"\nb";
    assert_eq!(expand(src, "cx_x", &mut log).as_deref(), Some(src));
    assert_eq!(log.len(), 1);
}

#[test]
fn a_bracket_that_never_closes_ends_the_swap() {
    for src in ["//@cx-lib cx_a", "//@cx-lib cx_a\nbody\n", "//@cx-lib cx_a\nbody\n//@cx-end cx_b\n"] {
        assert_eq!(swap(src, |_| Some("x".to_string())), None);
    }
    assert_eq!(
        swap("//@cx-lib é\n//@cx-end é\ntail é", |_| Some("ü".to_string())).as_deref(),
        Some("//@cx-lib é\nü\n//@cx-end é\ntail é")
    );
}
