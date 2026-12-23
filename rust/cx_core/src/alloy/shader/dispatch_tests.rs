use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use super::dispatch::*;
use super::edits::after_version;
use super::overrides::{Lookup, Source};
use super::program::DeviceOpts;
use super::source::get;
use super::tokens::Sizes;

type Lines = Vec<(bool, String)>;

/// A chain that holds some overrides, or a module, and remembers what it was asked for.
#[derive(Default)]
struct Chain {
    holds: Vec<(&'static str, String)>,
    module: Option<(&'static str, Vec<u8>)>,
    asked: Vec<String>,
}

impl Chain {
    fn of(resref: &'static str, text: impl Into<String>) -> Self {
        Self { holds: [(resref, text.into())].into(), ..Self::default() }
    }

    fn author(resref: &'static str) -> Self {
        Self { module: Some((resref, vec![1, 2, 3, 4])), ..Self::default() }
    }
}

impl Source for Chain {
    fn shd(&mut self, resref: &str) -> Lookup {
        self.asked.push(resref.into());
        if self.module.as_ref().is_some_and(|m| m.0 == resref) {
            return Lookup::Module;
        }
        self.holds.iter().find(|(r, _)| *r == resref).map_or(Lookup::Absent, |(_, t)| Lookup::Text(t.clone()))
    }

    fn module(&mut self, resref: &str) -> Option<Vec<u8>> {
        self.module.as_ref().filter(|m| m.0 == resref).map(|m| m.1.clone())
    }
}

const WALK: Dispatch = Dispatch::held("walk", "cx_deferred_cs");
const FILM: Dispatch = Dispatch::defined("film", "cx_deferred_cs", "CX_FILM_PASS 1", "");
const BLOOM: Dispatch = Dispatch { label: "bloom compute", file: "cx_bloom_cs", who: Who::Bloom, made: Made::Bloom };
const SSAO: Dispatch = Dispatch::pair(Who::Ssao, "ao", "cx_post_vs", "cx_ssao_fs", true);
const AT: At = At { side: 8, wave: false, packed: true };

fn sizes() -> Sizes {
    Sizes { cluster_cap: 64, sort_cap: 64, dyn_spheres: 16, cubes: 32, group: 8, ..Sizes::new() }
}

fn own(file: &str) -> String {
    get(&[file, ".glsl"].concat(), &mut Lines::new())
}

fn made(d: &Dispatch, at: At, from: From, chain: &mut Chain) -> (Resolved, Lines) {
    let mut log = Lines::new();
    let r = resolve(d, at, from, &sizes(), chain, &mut log);
    (r, log)
}

fn src(d: &Dispatch, at: At) -> String {
    made(d, at, From::Embedded, &mut Chain::default()).0.text.unwrap().src
}

#[test]
fn an_override_is_first_and_the_shipped_stage_after_it() {
    let mine = own("cx_deferred_cs") + "\n// mine\n";
    let mut chain = Chain::of("cx_deferred_cs", mine);
    let (r, log) = made(&WALK, AT, From::Chain, &mut chain);
    let text = r.text.unwrap();
    assert!(text.over && text.src.contains("// mine") && !r.stood_down && log.is_empty(), "{log:?}");
    let (r, _) = made(&WALK, AT, From::Shipped, &mut chain);
    let text = r.text.unwrap();
    assert!(!text.over && !text.src.contains("// mine"));
    assert!(chain.asked.iter().any(|a| a == "cx_pass"), "the shipped stage still takes the chain's libraries");
    chain.asked.clear();
    assert_eq!(made(&WALK, AT, From::Embedded, &mut chain).0.text.unwrap(), text);
    assert!(!chain.asked.iter().any(|a| a == "cx_pass" || a == "cx_deferred_cs"), "{:?}", chain.asked);
}

#[test]
fn an_override_that_breaks_a_contract_stands_down_said() {
    let loose = "#version 460 core\nlayout(local_size_x = 1) in;\nuniform mat4 uInvVp;\nvoid main() { }\n";
    let record = own("cx_deferred_cs").replace("struct CxDraw", "struct CxDraw { vec4 old; };\nstruct CxDrawNew");
    for (text, why) in [
        (loose.to_string(), "reads a uniform block's terms outside the block"),
        (record, "declares a CxDraw or CxChart record older than the extender's"),
    ] {
        let (r, log) = made(&WALK, AT, From::Chain, &mut Chain::of("cx_deferred_cs", text));
        let text = r.text.unwrap();
        assert!(r.stood_down && !text.over);
        assert_eq!(text.src, src(&WALK, AT));
        let line = ["AlloyRenderer: walk's override ", why, " -- building the embedded stage"].concat();
        assert_eq!(log, [(true, line)]);
    }
}

#[test]
fn a_shipped_stage_whose_record_a_library_broke_has_no_text() {
    let lib = own("cx_chartbuf").replace("struct CxChart", "struct CxChart { vec4 old; };\nstruct CxChartNew");
    let (r, log) = made(&WALK, AT, From::Chain, &mut Chain::of("cx_chartbuf", lib));
    assert_eq!(r, Resolved::default());
    assert_eq!(log, [(true, "AlloyRenderer: walk's CxDraw or CxChart record disagrees with the extender's".into())]);
}

#[test]
fn defines_stand_right_after_the_version() {
    let head = |d: &Dispatch, wave| {
        let s = src(d, At { wave, ..AT });
        s.lines().skip_while(|l| !l.starts_with("#version")).skip(1).take_while(|l| l.starts_with("#define CX_")).map(String::from).collect::<Vec<_>>()
    };
    let shadow = Dispatch::defined("shadow", "cx_deferred_cs", "", WAVE);
    let film = Dispatch::defined("film", "cx_deferred_cs", "CX_FILM_PASS 1", WAVE);
    assert_eq!(head(&shadow, false).first(), head(&WALK, true).first(), "no wave operations, no define");
    assert_eq!(head(&shadow, true)[0], "#define CX_WALK_WAVE 1");
    assert_eq!(head(&film, true)[..2], ["#define CX_FILM_PASS 1", "#define CX_WALK_WAVE 1"]);
    let cull = Dispatch::defined("cull", "cx_wx_cull_cs", REC_CAP_DEFINE, "CX_WX_WAVE 1");
    assert_eq!(head(&cull, true)[..2], ["#define CX_WX_REC_CAP 131072u", "#define CX_WX_WAVE 1"]);
}

#[test]
fn an_authors_module_is_for_the_stage_as_shipped() {
    let has = |d: &Dispatch, at, from| {
        made(d, at, from, &mut Chain::author("cx_deferred_cs")).0.text.unwrap().module.is_some()
    };
    let shadow = Dispatch::defined("shadow", "cx_deferred_cs", "", WAVE);
    let dust = Dispatch::defined("dust", "cx_deferred_cs", AIR_DIV, "");
    assert!(has(&WALK, AT, From::Chain) && has(&dust, AT, From::Chain));
    assert!(has(&shadow, At { wave: true, ..AT }, From::Chain), "wave operations leave its contract as it was");
    assert!(!has(&FILM, AT, From::Chain) && !has(&WALK, AT, From::Embedded));
    let ao = |from| made(&SSAO, AT, from, &mut Chain::author("cx_ssao_fs")).0.text.unwrap().module.is_some();
    assert!(ao(From::Chain) && ao(From::Shipped), "under either vertex stage");
    assert!(!ao(From::Embedded));
}

#[test]
fn the_blooms_override_has_to_take_the_side_and_the_format() {
    let stage = own("cx_bloom_cs");
    let run = |text: String, packed| made(&BLOOM, At { packed, ..AT }, From::Chain, &mut Chain::of("cx_bloom_cs", text));
    let (r, log) = run(stage.clone(), true);
    let text = r.text.unwrap();
    assert!(text.over && log.is_empty());
    assert!(text.src.contains("#version 460 core\n#define CX_BLOOM_PACKED 1\n#define CX_BLOOM_GROUP 8\n"));
    for (gone, why) in [
        ("CX_BLOOM_GROUP", " -- a group size of its own covers part of each level and leaves the rest unwritten, so the embedded stage builds"),
        ("CX_BLOOM_PACKED", " -- the levels are packed on this device and a storage qualifier that disagrees with them stores nothing defined, so the embedded stage builds"),
    ] {
        let (r, log) = run(stage.replace(gone, "CX_OTHER"), true);
        assert!(r.stood_down && !r.text.unwrap().over);
        let line = ["PostChainVk: the compute bloom's cx_bloom_cs override names no ", gone, why].concat();
        assert_eq!(log, [(true, line)]);
    }
    let (r, _) = run(stage.replace("CX_BLOOM_PACKED", "CX_OTHER"), false);
    assert!(r.text.unwrap().over, "wide levels need no packed form");
}

#[test]
fn a_half_size_hi_z_needs_the_shipped_base() {
    let half = Dispatch::chained("half", "cx_spd_c", Plain::HiZHalf, false);
    assert!(src(&half, AT).contains("CxInvZ"));
    let get = |text: String| made(&half, AT, From::Chain, &mut Chain::of("cx_spd_c", text)).0.text.unwrap();
    let crlf = own("cx_spd_c").replace('\n', "\r\n");
    assert!(get(crlf).over, "whatever its line ends");
    let other = own("cx_spd_c").replace("CxV CxBase(", "CxV  CxBase(");
    assert!(!get(other).over, "a text with a base of its own is passed over");
}

#[test]
fn every_text_of_its_own_is_whole() {
    let gather = Dispatch::plain(Who::Gather, "g", "", Plain::CasterCull { layers: false });
    let layers = Dispatch::plain(Who::Gather, "l", "", Plain::CasterCull { layers: true });
    let dry = Dispatch::plain(Who::Renderer, "d", "", Plain::DryScan);
    let half = Dispatch::plain(Who::Ssao, "h", "", Plain::HalfDepth);
    for d in [gather, layers, dry, half] {
        let s = src(&d, AT);
        assert!(s.starts_with("#version 460 core\n") && !s.contains('@'), "{}", d.label);
    }
    assert!(src(&gather, AT).contains("float lim = t * 1.4143 + 2.0 * r;"));
    assert!(src(&dry, AT).contains("local_size_x = 8, local_size_y = 8"));
}

#[test]
fn a_pair_may_declare_no_loose_uniform() {
    let t = made(&SSAO, AT, From::Embedded, &mut Chain::default()).0.text.unwrap();
    assert_eq!(SSAO.loose(&translate(&SSAO, &t, DeviceOpts::default())), None);
    let t = Text { src: after_version(&t.src, "uniform vec4 uMine;\n"), ..t };
    let why = SSAO.loose(&translate(&SSAO, &t, DeviceOpts::default())).unwrap();
    assert!(why.starts_with("declares 1 loose uniforms (uMine first) -- the pass fills the CxSsao block alone"), "{why}");
}
