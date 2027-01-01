use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::overrides::{Lookup, Source};
use super::program::DeviceOpts;
use super::slots::*;
use super::source::get;
use super::tokens::Sizes;
use super::units::Units;

type Lines = Vec<(bool, String)>;

/// A chain that holds some overrides and remembers what it was asked for.
#[derive(Default)]
struct Chain {
    holds: Vec<(&'static str, String)>,
    asked: Vec<String>,
}

impl Chain {
    fn of(resref: &'static str, text: impl Into<String>) -> Self {
        Self { holds: [(resref, text.into())].into(), asked: Vec::new() }
    }
}

impl Source for Chain {
    fn shd(&mut self, resref: &str) -> Lookup {
        self.asked.push(resref.into());
        self.holds.iter().find(|(r, _)| *r == resref).map_or(Lookup::Absent, |(_, t)| Lookup::Text(t.clone()))
    }
}

const STAGE: Slot = Slot::stage("sharpen", "cx_sharpen_fs");
const PAIR: Slot = Slot::chain("resolve", "PostChainVk resolve", "cx_resolve_fs", "the resolve");
const GUI: Slot = Slot::of("Alloy GUI", "cx_gui_v", "cx_gui_f", Made::Interface);

fn sizes() -> Sizes {
    Sizes { cluster_cap: 64, sort_cap: 64, dyn_spheres: 16, cubes: 32, group: 8, ..Sizes::new() }
}

fn own(file: &str) -> String {
    get(&[file, ".glsl"].concat(), &mut Lines::new())
}

fn ladder(slot: &Slot, hosted: Option<Hosted>, chain: &mut Chain) -> (Ladder, Lines) {
    let mut log = Lines::new();
    let l = resolve(slot, hosted, &sizes(), chain, &mut log);
    (l, log)
}

/// Each rung as whether it is the last one.
fn lasts(l: &Ladder) -> Vec<bool> {
    l.rungs.iter().map(|r| r.last).collect()
}

/// The shipped stage with a line that changes nothing it does.
fn good(file: &str) -> String {
    own(file) + "\n// an override\n"
}

#[test]
fn two_names_on_one_unit_are_found_and_only_among_the_unbound() {
    assert_eq!(shared_unit("uniform sampler2D uSrc;\nuniform sampler2D uHdr;\n").as_deref(), Some("uSrc and uHdr on unit 10"));
    assert_eq!(shared_unit("/*\nuniform sampler2D uSrc;\n*/\nuniform sampler2D uHdr;\n"), None);
    assert_eq!(shared_unit("uniform sampler2D uOverlay;\nuniform sampler2D uVel;\n"), None);
    assert_eq!(shared_unit("layout(binding = 3) uniform sampler2D uSrc;\nuniform sampler2D uHdr;\n"), None);
}

#[test]
fn a_content_sampler_takes_a_unit_no_name_has() {
    let u = units_for("uniform sampler2D uSrc;\nuniform sampler2D uMine;\nlayout(binding = 7) uniform sampler2D uB;\nuniform sampler3D uOther;\n");
    assert_eq!((u["uSrc"], u["uMine"], u["uOther"], u.get("uB")), (10, 40, 41, None));
    assert_eq!(u.len(), Units::Post.table().len() + 2);
}

#[test]
fn a_stock_slot_is_offered_once_and_an_overridden_one_twice() {
    for (slot, file) in [(&STAGE, "cx_sharpen_fs"), (&PAIR, "cx_resolve_fs")] {
        let (l, _) = ladder(slot, None, &mut Chain::default());
        assert_eq!((lasts(&l), l.refused), ([true].into(), false), "{file}");
        assert_eq!((l.rungs[0].vs.clone(), l.rungs[0].fs.clone()), (own("cx_post_vs"), own(file)));
        let (l, _) = ladder(slot, None, &mut Chain::of(file, good(file)));
        assert_eq!((lasts(&l), l.refused), ([false, true].into(), false), "{file}");
        assert!(l.rungs[0].fs.contains("// an override"));
        assert_eq!(l.rungs[1].fs, own(file));
    }
}

#[test]
fn a_stage_that_leaves_display_space_is_stood_down_before_any_build() {
    for bad in [good("cx_sharpen_fs") + "vec3 CxLinear(vec3 c);\n", good("cx_sharpen_fs").replace("uSrc", "uElse")] {
        let (l, log) = ladder(&STAGE, None, &mut Chain::of("cx_sharpen_fs", bad));
        assert_eq!((lasts(&l), l.refused), ([true].into(), true));
        assert_eq!(l.rungs[0].fs, own("cx_sharpen_fs"));
        assert!(log.iter().any(|(_, t)| t.starts_with("PostStack: the sharpen override is refused on Vulkan too")), "{log:?}");
    }
}

#[test]
fn a_hosted_chain_that_breaks_the_contract_offers_nothing() {
    let fbpost = Slot::stage("fbpost", "cx_fbpost_fs");
    let ok = own("cx_sharpen_fs");
    let broken = ok.clone() + "vec3 CxLinear(vec3 c);\n";
    let run = |fs: &str, images| ladder(&fbpost, Some(Hosted { fs, images }), &mut Chain::default()).0;
    assert_eq!(run(&broken, None), Ladder { rungs: Vec::new(), refused: true });
    let l = run(&ok, None);
    assert_eq!((l.rungs[0].fs.as_str(), lasts(&l)), (ok.as_str(), [true].into()));
    assert_eq!(lasts(&run(&ok, Some(&[]))), [false], "the chain is built again without its native stage");
}

#[test]
fn the_fused_stage_sits_out_a_module_that_overrides_a_half() {
    let (l, _) = ladder(&Slot::FUSED, None, &mut Chain::default());
    assert_eq!(lasts(&l), [true]);
    assert!(l.rungs[0].fs.contains("return CxVibStage(CxSharpStage(c));"));
    for half in ["cx_sharpen_fs", "cx_vibrance_fs", "cx_post_vs"] {
        assert_eq!(ladder(&Slot::FUSED, None, &mut Chain::of(half, "void main() { }")).0, Ladder::default(), "{half}");
    }
}

#[test]
fn a_shipped_slot_asks_the_chain_for_nothing() {
    let mut chain = Chain::of("cx_oitresolve_f", "void main() { }");
    let react = Slot::of("oit reactive", "cx_fullscreen_v", "cx_oitresolve_f", Made::Shipped("CX_OIT_REACT_ONLY 1"));
    let (l, _) = ladder(&react, None, &mut chain);
    assert_eq!((lasts(&l), chain.asked.len()), ([true].into(), 0));
    assert!(l.rungs[0].fs.contains("#define CX_OIT_REACT_ONLY 1\n"));
}

#[test]
fn the_interface_goes_back_to_the_shipped_libraries() {
    assert_eq!(lasts(&ladder(&GUI, None, &mut Chain::default()).0), [true]);
    let lib = good("cx_guilib");
    let (l, _) = ladder(&GUI, None, &mut Chain::of("cx_guilib", lib));
    assert_eq!(lasts(&l), [false, true]);
    assert!(l.rungs[0].fs.contains("// an override") && !l.rungs[1].fs.contains("// an override"));
}

#[test]
fn the_area_change_takes_a_servers_look_and_goes_back_to_the_stock_one() {
    let area = Slot::of("Alloy area change", "cx_fullscreen_v", "cx_areaswap_f", Made::Interface);
    let look = "vec3 CxAreaChangeShade(CxAreaChange a) { return mix(CxAreaOld(a.uv), CxAreaNew(a.uv), a.arrive); } // THEIRS\n";
    let (l, _) = ladder(&area, None, &mut Chain::of("cx_areachange", look));
    assert_eq!(lasts(&l), [false, true]);
    assert!(l.rungs[0].fs.contains("THEIRS") && !l.rungs[0].fs.contains("CxFlakes"), "nothing of the stock look is left");
    assert!(!l.rungs[1].fs.contains("THEIRS") && l.rungs[1].fs.contains("CxFlakes"));
    // the first line of the look is line 1 to the compiler
    assert!(l.rungs[0].fs.contains(&["#line 0\n//@cx-lib cx_areachange\n", look].concat()));
}

#[test]
fn a_weighted_pass_wraps_the_stage_and_ends_with_its_own_main() {
    let mut log = Lines::new();
    let fs = interface_text("cx_gui_f", true, &sizes(), &mut Chain::default(), &mut log);
    assert!(is_model(&fs));
    for front in [true, false] {
        let w = weighted(&fs, front, &sizes(), &mut Chain::default(), &mut log).unwrap();
        assert_eq!((w.matches("void main()").count(), w.matches("void CxModelShade()").count()), (1, 1));
        assert!(w.find("void CxModelShade()") < w.find("void main()"));
        assert!(!w.contains("CX_MODEL_FRONT_CUT"));
        assert_eq!(w.contains("if (frag.a <= 0.5) discard;"), front);
    }
    assert_eq!(weighted("void main() { }", true, &sizes(), &mut Chain::default(), &mut log), None);
    assert!(!is_model("out vec4 frag;\nvoid main() { }"));
}

fn image(name: &str, history: bool, volume: bool) -> StageImage<'_> {
    StageImage { name, history, volume }
}

#[test]
fn stage_images_take_units_of_their_own() {
    let list = [image("uA", true, false), image("uV", false, true)];
    let text = "uniform sampler2D uA;\nuniform sampler2D uA_prev;\nuniform sampler3D uV;\nlayout(rgba16f) uniform image2D uOut;\n";
    let u = stage_units(Units::Post.table(), text, &list, 0).unwrap();
    assert_eq!((u["uA"], u["uA_prev"], u["uV"], u.get("uOut")), (STAGE_UNIT_BASE, 37, 38, None));
    // a unit the program's own text names is passed over
    let hosted = ["layout(binding = 36) uniform sampler2D uOurs;\nlayout(binding = 38) uniform sampler2D uToo;\nlayout(binding = 39, r32f) uniform image2D uImg;\n", text].concat();
    let u = stage_units(Units::Post.table(), &hosted, &list, 0).unwrap();
    assert_eq!((u["uA"], u["uA_prev"], u["uV"]), (37, 39, 40));
    // the image a pass writes keeps its image unit though a sampler of its name stands earlier
    let both = "uniform sampler2D uA;\nlayout(rgba16f) uniform image2D uA;\n";
    assert_eq!(stage_units(Default::default(), both, &list, 1).unwrap()["uA"], 0);
}

#[test]
fn a_stage_image_that_cannot_be_met_says_why() {
    let why = |text: &str, list: &[StageImage], storage| stage_units(Default::default(), text, list, storage).unwrap_err();
    let plain = [image("uA", false, false), image("uB", false, false)];
    assert_eq!(why("uniform sampler2D uA_prev;\n", &plain, 6), "the program reads `uA_prev`, but `uA` is not declared `history`");
    assert_eq!(why("uniform sampler3D uA;\n", &plain, 6), "`uA` is declared 3D but its cx_image is 2d");
    let two = "layout(rgba16f) uniform image2D uA;\nlayout(rgba16f) uniform image2D uB;\n";
    assert_eq!(why(two, &plain, 1), "more than 1 image units are needed");
    let names: Vec<String> = (0..13).map(|i| ["uImg", &i.to_string()].concat()).collect();
    let many: Vec<StageImage> = names.iter().map(|n| image(n, false, false)).collect();
    let text: String = names.iter().map(|n| ["uniform sampler2D ", n, ";\n"].concat()).collect();
    assert!(stage_units(Default::default(), &text, &many[..12], 6).is_ok());
    assert_eq!(why(&text, &many, 6), "more than 12 stage samplers are needed on Vulkan");
    let hosted = ["layout(binding = 36) uniform sampler2D uOurs;\n", &text].concat();
    assert!(stage_units(Default::default(), &hosted, &many[..11], 6).is_ok());
    assert_eq!(why(&hosted, &many[..12], 6), "more than 11 stage samplers are needed on Vulkan");
}

#[test]
fn the_resolve_pushes_its_terms() {
    assert_eq!(RESOLVE_TAIL_BYTES, 60);
    let slot = Slot { tail: true, ..PAIR };
    let (l, mut log) = ladder(&slot, None, &mut Chain::default());
    let t = translate(&slot, &l.rungs[0], &[], &sizes(), DeviceOpts::default(), &mut log).unwrap();
    assert_eq!(t.error, None);
    assert!(!t.loose.iter().any(|u| u.name == "uExposure"), "pushed, so not in the block");
    let bare = translate(&PAIR, &l.rungs[0], &[], &sizes(), DeviceOpts::default(), &mut log).unwrap();
    assert!(bare.loose.iter().any(|u| u.name == "uExposure"));
}

#[test]
fn an_smaa_slot_is_made_at_its_own_preset() {
    let of = |p| {
        let slot = Slot::smaa(true, p);
        let (l, mut log) = ladder(&slot, None, &mut Chain::default());
        translate(&slot, &l.rungs[0], &[], &sizes(), DeviceOpts::default(), &mut log).unwrap().fs
    };
    assert_eq!(Slot::smaa(true, 3).sizes(&sizes()).aa, 3);
    assert_ne!(of(0), of(3));
    assert!(!of(1).contains("$AA$"));
}
