//! The looks file's reader: a good parse, each refusal with the rest surviving, the open column set, vector cells,
//! a reload replacing the set, a drawn look vanishing, and the precedence of a sent profile. The two files under
//! `tools/sky` hold this reader and gen.py's to one outcome.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use super::looks::{Fault, LookSet, LooksFrom, MAX_LOOKS};
use super::*;

const CASES: &str = include_str!("../../../../../tools/sky/looks_cases.2da");
const CASES_OUTCOME: &str = include_str!("../../../../../tools/sky/looks_cases.outcome");
const SHIPPED_OUTCOME: &str = include_str!("../../../../../tools/sky/cx_skylooks.outcome");

fn parse(text: &str) -> LookSet {
    LookSet::parse(text.as_bytes(), LooksFrom::Content)
}

fn packed(e: &SkyEngine) -> Vec<f32> {
    let mut out = vec![f32::NAN; SKY_FLOATS];
    assert!(e.pack(0.0, &mut out));
    out
}

fn value<'a>(set: &'a LookSet, id: &str, name: &str) -> &'a [f32] {
    let f = field(name).unwrap();
    &set.get(id).unwrap_or_else(|| panic!("no look {id}"))[f.offset..f.offset + f.width]
}

fn faults(set: &LookSet) -> Vec<(Fault, Option<usize>, Option<&str>)> {
    set.refusals().iter().map(|r| (r.fault, r.row, r.column.as_deref())).collect()
}

/// The outcome file's lines, its comments dropped.
fn expected(file: &str) -> String {
    let mut out = String::new();
    for l in file.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        out.push_str(l);
        out.push('\n');
    }
    out
}

#[test]
fn a_good_file_reads_every_row_in_any_column_order() {
    // the columns in any order and any case, a DEFAULT line, a BOM, CRLF and tabs
    let set = parse(
        "\u{feff}2DA V2.0\r\nDEFAULT: ****\r\n\r\n   stars\tdescription CLOUD_BASE_KM LABEL\r\n\
         0 0 \"Dark: no stars.\" **** dark\r\n\
         1 **** \"Low clouds.\" 0.5,0.4,0.1,0.2 low\r\n",
    );
    assert!(set.refusals().is_empty(), "{}", set.report());
    assert_eq!(set.from(), LooksFrom::Content);
    let ids: Vec<&str> = set.looks().iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, ["default", "dark", "low"]);
    assert_eq!(set.list(), "default: The schema defaults: a temperate blue day, a red dusk and a starry night. Any weather.\ndark: Dark: no stars.\nlow: Low clouds.");
    assert_eq!(value(&set, "dark", "STARS"), &[0.0]);
    assert_eq!(value(&set, "low", "CLOUD_BASE_KM"), &[0.5, 0.4, 0.1, 0.2]);
    // a **** cell is the field's default, and so is every column the file does not have
    let defaults = set.get("default").unwrap();
    let stars = field("STARS").unwrap();
    assert_eq!(value(&set, "low", "STARS"), &defaults[stars.offset..stars.offset + 1]);
    let shape = field("CLOUD_SHAPE_KM").unwrap();
    assert_eq!(value(&set, "dark", "CLOUD_SHAPE_KM"), &defaults[shape.offset..shape.offset + 1]);
    assert_eq!(set.summary(), "3 look(s) from the module's cx_skylooks.2da, 0 refused");
    assert_eq!(set.find("DARK"), Some("dark"), "sky.look ignores case");
}

#[test]
fn any_profile_field_is_a_column_and_an_array_takes_a_prefix() {
    // every field a profile may set is a column the reader takes: the set is the schema's, not a fixed list
    let names: Vec<&str> = FIELDS.iter().filter(|f| f.group != Group::State).map(|f| f.name).collect();
    let mut text = String::from("2DA V2.0\n\n Label Description");
    for n in names.iter() {
        text.push(' ');
        text.push_str(n);
    }
    text.push_str("\n0 all \"Every field at its default.\"");
    let set_cells: Vec<String> = FIELDS
        .iter()
        .filter(|f| f.group != Group::State)
        .map(|f| f.defaults.iter().map(|v| alloc::format!("{v:e}")).collect::<Vec<_>>().join(","))
        .collect();
    for c in set_cells.iter() {
        text.push(' ');
        text.push_str(c);
    }
    let set = parse(&text);
    assert!(set.refusals().is_empty(), "{}", set.report());
    assert_eq!(set.get("all"), set.get("default"), "each default written back reads as itself");
    assert_eq!(set.looks()[1].set.len(), names.len());
    // an array takes 1..its width numbers, the rest stay at their defaults
    let set = parse("2DA V2.0\n\n Label Description STAR_LAYERS_HDR SKY_RAY_SCAT\n0 a \"Two layers.\" 9,8 1e-3,+2.5e-2,-0\n");
    assert!(set.refusals().is_empty(), "{}", set.report());
    let layers = value(&set, "a", "STAR_LAYERS_HDR");
    let f = field("STAR_LAYERS_HDR").unwrap();
    assert_eq!(&layers[..2], &[9.0, 8.0]);
    assert_eq!(&layers[2..], &f.defaults[2..]);
    let scat = value(&set, "a", "SKY_RAY_SCAT");
    assert_eq!(scat, &[0.001, 0.025, -0.0]);
    assert!(scat[2].is_sign_negative(), "-0 is read as written");
}

#[test]
fn each_bad_part_is_refused_and_the_rest_loads() {
    let set = parse(CASES);
    assert_eq!(set.outcome(), expected(CASES_OUTCOME), "the hand-written outcome of tools/sky/looks_cases.2da");
    // every fault the reader knows is in the cases, but the file-wide ones, which the next test covers
    for f in [
        Fault::Unknown,
        Fault::State,
        Fault::Twice,
        Fault::Cells,
        Fault::Id,
        Fault::Default,
        Fault::Description,
        Fault::Count,
        Fault::Number,
        Fault::Finite,
        Fault::Range,
        Fault::Cap,
    ] {
        assert!(set.refusals().iter().any(|r| r.fault == f), "the cases lack a {f:?} refusal");
    }
    assert_eq!(set.looks().len(), MAX_LOOKS, "the good rows load up to the cap");
    // each reason names the file, the row (its label too) and the column
    let reasons: Vec<&str> = set.refusals().iter().map(|r| r.reason.as_str()).collect();
    assert!(reasons.contains(&"the module's cx_skylooks.2da column nosuchfield: no such field (the names are the field reference's); the column is ignored"), "{reasons:#?}");
    assert!(reasons.iter().any(|r| r.starts_with("the module's cx_skylooks.2da column SKY_TIME: the engine writes SKY_TIME")));
    assert!(reasons.iter().any(|r| r.starts_with("the module's cx_skylooks.2da row 9 (range) column STARS: STARS 2 is outside 0..1")), "{reasons:#?}");
    assert!(reasons.iter().any(|r| r.starts_with("the module's cx_skylooks.2da row 3 (default): the look default is the schema defaults")));
    assert!(reasons.iter().any(|r| r.starts_with("the module's cx_skylooks.2da row 6 (count) column SKY_RAY_SCAT: SKY_RAY_SCAT takes an array of 3 numbers")), "{reasons:#?}");
    // the default row did not restyle default
    let mut fresh = vec![0.0f32; SKY_FLOATS];
    for f in FIELDS.iter() {
        fresh[f.offset..f.offset + f.width].copy_from_slice(f.defaults);
    }
    assert_eq!(set.get("default"), Some(&fresh[..]));
    assert!(set.summary().ends_with(&alloc::format!("{} refused", set.refusals().len())));
}

#[test]
fn a_file_that_cannot_be_read_leaves_only_default() {
    for (text, fault) in [
        ("", Fault::Header),
        ("2DA V1.0\n\nLabel Description\n0 a \"A.\"\n", Fault::Header),
        ("not a table at all", Fault::Header),
        ("2DA V2.0\n", Fault::Header),
        ("2DA V2.0\n\n Label STARS\n0 a 0\n", Fault::Columns),
        ("2DA V2.0\n\n Description STARS\n0 \"A.\" 0\n", Fault::Columns),
    ] {
        let set = parse(text);
        assert_eq!(faults(&set), [(fault, None, None)], "{text:?}");
        assert_eq!(set.looks().len(), 1, "{text:?}");
        assert_eq!(set.looks()[0].id, "default");
        assert!(set.report().contains("only the look default is held"), "{}", set.report());
    }
    // not UTF-8: refused where it lands, read lossily
    let set = LookSet::parse(b"2DA V2.0\n\nLabel Description\n0 a \"Caf\xe9.\"\n0 b\xff \"B.\"\n", LooksFrom::Content);
    assert_eq!(faults(&set), [(Fault::Id, Some(1), None)]);
    assert_eq!(set.looks()[1].description, "Caf\u{fffd}.");
}

#[test]
fn cx_ships_its_looks_with_nothing_refused_and_gen_py_agrees() {
    let set = LookSet::shipped();
    assert!(set.refusals().is_empty(), "{}", set.report());
    assert_eq!(set.from(), LooksFrom::Cx);
    assert!(set.summary().starts_with(&alloc::format!("{} look(s) from CX's cx_skylooks.2da, 0 refused", set.looks().len())));
    for id in ["default", "avernus", "shadowfell", "feywild", "astral", "ashfall", "anauroch", "wildspace"] {
        assert!(set.get(id).is_some(), "CX ships {id}");
    }
    assert_eq!(set.outcome(), expected(SHIPPED_OUTCOME), "tools/sky/cx_skylooks.outcome is gen.py's reading of the same file");
}

#[test]
fn a_reload_replaces_the_whole_set() {
    let mut s = SkySession::new();
    s.server_apply("sky.look", "avernus", 0.0).unwrap();
    let avernus = packed(s.engine());
    // a module's file: CX's looks are gone, and only the file's are known
    s.set_looks(parse("2DA V2.0\n\nLabel Description STARS\n0 storm \"A storm sky.\" 0\n"));
    assert!(s.engine().looks().get("avernus").is_none());
    let r = s.local_apply("sky.look", "ashfall", 0.0).unwrap_err();
    assert_eq!(r, "sky.look: unknown look 'ashfall'; the looks are default, storm");
    s.local_apply("sky.look", "storm", 0.0).unwrap();
    assert_eq!(packed(s.engine())[field("STARS").unwrap().offset], 0.0);
    assert!(s.status(0.0).contains("drawn look storm (built-in); looks 2 look(s) from the module's cx_skylooks.2da, 0 refused;"), "{}", s.status(0.0));
    // and back to CX's: the server's look draws again once the player's goes
    s.set_looks(LookSet::shipped());
    s.local_clear();
    assert_eq!(packed(s.engine()), avernus);
}

#[test]
fn a_drawn_look_the_reload_lost_draws_the_defaults_until_it_returns() {
    let mut s = SkySession::new();
    s.server_apply("sky.look", "Avernus", 0.0).unwrap();
    let avernus = packed(s.engine());
    let defaults = packed(&SkyEngine::new());
    s.set_looks(parse("2DA V2.0\n\nLabel Description\n0 other \"Another look.\"\n"));
    assert_eq!(packed(s.engine()), defaults);
    assert!(s.status(0.0).contains("drawn look avernus (missing: defaults);"), "{}", s.status(0.0));
    // a rebuild (a local line coming and going) keeps the server's line held by id
    s.local_apply("sky.look", "other", 0.0).unwrap();
    s.local_clear();
    assert!(s.status(0.0).contains("drawn look avernus (missing: defaults);"), "{}", s.status(0.0));
    // the look comes back with CX's file, and draws as before
    s.set_looks(LookSet::shipped());
    assert_eq!(packed(s.engine()), avernus);
    assert!(s.status(0.0).contains("drawn look avernus (built-in);"), "{}", s.status(0.0));
    // a blend side that lost its look draws the defaults too
    let mut e = SkyEngine::new();
    e.apply("sky.blend", r#"{"a":"avernus"}"#, 0.0).unwrap();
    e.set_looks(Arc::new(parse("2DA V2.0\n\nLabel Description\n")));
    assert_eq!(packed(&e), defaults);
    assert!(e.status(0.0).contains("drawn avernus>avernus w=0.00 (missing: defaults);"), "{}", e.status(0.0));
}

#[test]
fn a_sent_profile_wins_over_a_look_from_any_file() {
    let mut e = SkyEngine::with_looks(Arc::new(parse("2DA V2.0\n\nLabel Description STARS\n0 storm \"A storm sky.\" 0\n")));
    e.apply("sky.look", "storm", 0.0).unwrap();
    e.apply("sky.profile.storm", r#"{"CLOUD_SHAPE_KM":10}"#, 0.0).unwrap();
    let b = packed(&e);
    assert_eq!(b[field("STARS").unwrap().offset], 1.0, "nothing of the look is left");
    assert_eq!(b[field("CLOUD_SHAPE_KM").unwrap().offset], 10.0);
    assert!(e.status(0.0).contains("drawn look storm (sent profile);"), "{}", e.status(0.0));
    // the looks do not count against the profile cap, however many the file holds
    for i in 1..MAX_PROFILES {
        e.apply(&alloc::format!("sky.profile.p{i}"), "{}", 0.0).unwrap();
    }
    assert!(e.apply("sky.profile.one_more", "{}", 0.0).is_err());
    e.apply("sky.look", "default", 0.0).unwrap();
    // a sent profile under an id no look has: sky.look still refuses it, it is not a look
    assert!(e.apply("sky.look", "p1", 0.0).is_err());
}
