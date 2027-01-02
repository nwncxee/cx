use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use super::overrides::{Cache, Lookup, MAX_BYTES, Pair, Source, Stage, blocks_safe, decode, lib, pair, pass_safe, read_pair, stale, swap};
use super::source::{LIB_MARK, get};

type Lines = Vec<(bool, String)>;

/// A chain that answers from a list and keeps what it was asked for, in order.
#[derive(Default)]
struct Fake {
    holds: Vec<(&'static str, String)>,
    asked: Vec<String>,
}

impl Fake {
    fn of(holds: &[(&'static str, &str)]) -> Self {
        Self { holds: holds.iter().map(|(r, t)| (*r, t.to_string())).collect(), asked: Vec::new() }
    }
}

impl Source for Fake {
    fn shd(&mut self, resref: &str) -> Lookup {
        self.asked.push(resref.into());
        self.holds.iter().find(|(r, _)| *r == resref).map_or(Lookup::Absent, |(_, t)| Lookup::Text(t.clone()))
    }
}

const VS: &str = "cx_own_vs";
const FS: &str = "cx_own_fs";
const LOOSE: &str = "#version 460 core\nuniform vec3 uAreaAmbient;\nvoid main() { }\n";

fn embedded(resref: &str) -> String {
    get(&[resref, ".glsl"].concat(), &mut Lines::new())
}

fn build(chain: &mut Fake, log: &mut Lines) -> Pair {
    let (vs, fs) = (embedded(VS), embedded(FS));
    pair(Stage { resref: VS, embedded: &vs }, Stage { resref: FS, embedded: &fs }, chain, "test", false, log)
}

#[test]
fn bytes_are_told_apart() {
    let mut log = Lines::new();
    let module = [0x03, 0x02, 0x23, 0x07, 0, 0, 0, 0];
    assert_eq!(decode("cx_a", &module, false, false, &mut log), Lookup::Module);
    assert_eq!(decode("cx_a", &module, true, false, &mut log), Lookup::Module);
    assert_eq!(decode("cx_a", &vec![b'x'; MAX_BYTES + 1], false, false, &mut log), Lookup::Refused);
    assert_eq!(decode("cx_a", b"\xEF\xBB\xBF\xEF\xBB\xBFvoid", false, false, &mut log), Lookup::Text("void".into()));
    assert_eq!(decode("cx_a", b"", false, false, &mut log), Lookup::Text(String::new()));
    assert_eq!(decode("cx_a", b"a\xFFb", false, false, &mut log), Lookup::Text("a\u{fffd}b".into()));
    let want = [
        (false, "shader override: cx_a.shd is a SPIR-V module, not text -- IGNORED, set alloy.spirv=1 in cx.cfg to accept it"),
        (false, "shader override: cx_a.shd is a SPIR-V module, not text -- the stage's own text still answers for its interface"),
        (true, "shader override: refused cx_a.shd (4194305 bytes > 4194304 byte ceiling)"),
        (false, "shader override: cx_a.shd from resman (10 bytes)"),
        (false, "shader override: cx_a.shd from resman (0 bytes)"),
        (false, "shader override: cx_a.shd from resman (3 bytes)"),
    ];
    assert_eq!(log, want.map(|(always, line)| (always, line.to_string())));
}

#[test]
fn a_quiet_read_still_says_a_text_past_the_include_budget() {
    let mut log = Lines::new();
    assert_eq!(decode("cx_a", b"x", false, true, &mut log), Lookup::Text("x".into()));
    assert_eq!(decode("cx_a", &vec![b'x'; MAX_BYTES + 1], false, true, &mut log), Lookup::Refused);
    assert!(log.is_empty());
    let bomb = "#include \"cx_pass.glsl\"\n".repeat(300);
    assert_eq!(decode("cx_a", bomb.as_bytes(), false, true, &mut log), Lookup::Refused);
    assert!(log.len() == 1 && log[0].0, "{log:?}");
}

#[test]
fn a_pair_nothing_reaches_is_the_embedded_one() {
    let (mut chain, mut log) = (Fake::default(), Lines::new());
    assert_eq!(build(&mut chain, &mut log), Pair::default());
    assert_eq!(chain.asked[..2], [VS, FS], "the stages are asked for before any library");
    assert!(log.is_empty());
}

#[test]
fn a_stage_override_wins_and_its_own_libraries_are_swapped() {
    let body = "#version 460 core\n//@cx-lib cx_probe_lib\nold\n//@cx-end cx_probe_lib\nvoid main() { }\n";
    let mut chain = Fake::of(&[(FS, body), ("cx_probe_lib", "new\n")]);
    let p = build(&mut chain, &mut Lines::new());
    assert!(p.staged && p.vs.is_none());
    assert_eq!(p.fs, Some(body.replace("old", "new")));
}

#[test]
fn a_library_swap_alone_leaves_the_stages_embedded() {
    let fs = embedded(FS);
    let at = fs.find(LIB_MARK).unwrap() + LIB_MARK.len();
    let name: &'static str = String::from(&fs[at..at + fs[at..].find('\n').unwrap()]).leak();
    let text = ["// swapped\n", &embedded(name)].concat();
    let p = build(&mut Fake::of(&[(name, &text)]), &mut Lines::new());
    assert!(!p.staged && p.fs.unwrap().contains("// swapped\n"));
}

#[test]
fn a_pair_that_reads_a_blocks_term_loose_goes_back_whole() {
    let mut log = Lines::new();
    let good = "#version 460 core\nvoid main() { }\n";
    let holds = [(VS, good), (FS, LOOSE)];
    assert_eq!(build(&mut Fake::of(&holds), &mut log), Pair::default());
    let line = "test: an override .shd reads a uniform block's terms outside the block -- building the embedded default";
    assert_eq!(log, [(false, line.to_string())]);
    // unchecked, for the caller that compares before it checks
    let (vs, fs) = (embedded(VS), embedded(FS));
    let raw = read_pair(
        Stage { resref: VS, embedded: &vs },
        Stage { resref: FS, embedded: &fs },
        &mut Fake::of(&holds),
        &mut Lines::new(),
    );
    assert_eq!(raw, Pair { vs: Some(good.into()), fs: Some(LOOSE.into()), staged: true });
}

#[test]
fn a_library_that_breaks_a_block_leaves_the_text_as_it_was() {
    const SRC: &str = "#version 460 core\n//@cx-lib cx_x\nfloat a;\n//@cx-end cx_x\nvoid main() { }\n";
    let mut log = Lines::new();
    assert_eq!(lib(SRC, &mut Fake::of(&[("cx_x", "uniform mat4 uSunVp[4];\n")]), "test", false, &mut log), None);
    let line = "test: a library override .shd reads a uniform block's terms outside the block -- using the embedded libraries";
    assert_eq!(log, [(false, line.to_string())]);
    let same = Fake::of(&[("cx_x", "float a;\n")]);
    let (mut a, mut b) = (same, Fake::of(&[("cx_x", "float a;\n")]));
    assert_eq!(lib(SRC, &mut a, "test", false, &mut log), None, "the same text again is no change");
    assert_eq!(swap(SRC, &mut b, &mut log).as_deref(), Some(SRC));
    let good = lib(SRC, &mut Fake::of(&[("cx_x", "float b;\n")]), "test", false, &mut log);
    assert_eq!(good, Some(SRC.replace("float a", "float b")));
    assert_eq!(log.len(), 1);
}

/// Hand-written texts, as the C# suites pin the same rule through the export.
#[test]
fn the_block_guard_refuses_a_loose_or_stale_member() {
    let mut log = Lines::new();
    let deferred = embedded("cx_deferred_cs");
    let loose = "#version 460 core\nuniform mat4 uInvVp;\nvoid main() { }";
    assert!(!blocks_safe(&deferred, loose, &mut log));
    assert!(blocks_safe(&embedded("cx_defshadow_cs"), loose, &mut log), "never a block member there");
    assert!(!blocks_safe(&deferred, &deferred.replace("int uTiles;", "int uTileN;"), &mut log));
    assert!(blocks_safe(&deferred, &deferred, &mut log));
    assert!(pass_safe("uniform ivec3 uGrid;\nvoid main() { }", &mut log) && !pass_safe(LOOSE, &mut log));
    assert!(log.is_empty(), "every block's library is embedded: {log:?}");
}

/// A copy of the lit stage's G-buffer library from before its last target was an integer builds, and writes nothing defined.
#[test]
fn a_copy_that_still_writes_the_water_as_a_float_is_refused() {
    let mut log = Lines::new();
    let (now, splash) = (embedded("cx_ownlit_fs"), embedded("cx_wx_sv"));
    for (own, new, old) in [(&now, "out uint oGb3", "out float oGb3"), (&splash, " usampler2D uWxStand", " sampler2D uWxStand")] {
        assert!(own.contains(new), "the embedded stage declares {new}");
        assert_eq!(stale(own, own, &mut log), None);
        assert_eq!(stale(own, &own.replace(new, old), &mut log), Some("declares the G-buffer's water as a float"));
    }
    let old = embedded("cx_gbuf").replace("out uint oGb3", "out float oGb3");
    assert_eq!(lib(&now, &mut Fake::of(&[("cx_gbuf", &old)]), "test", false, &mut log), None);
    assert_eq!(log, [(false, "test: a library override .shd declares the G-buffer's water as a float -- using the embedded libraries".into())]);
}

#[test]
fn a_kept_answer_is_found_whatever_the_case_and_dropped_by_an_edge() {
    let mut c = Cache::new();
    c.put("Cx_Lit", Lookup::Absent);
    c.put("cx_wide", Lookup::Text("t".into()));
    assert_eq!((c.get("cx_lit"), c.get("CX_WIDE")), (Some(Lookup::Absent), Some(Lookup::Text("t".into()))));
    assert_eq!(c.get("cx_other"), None);
    c.clear();
    assert_eq!(c.get("cx_lit"), None);
}
