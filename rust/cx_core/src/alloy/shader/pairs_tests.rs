//! Pairs over a chain that holds a few stages, spliced into the shipped lit and sky stages: what is hosted where, what each
//! variant compiles under, and why a pair does not run.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::overrides::{Lookup, Source};
use super::pairs::{Names, NoProgram, Pair, Read, Sky, Variant, images, read, sky, sky_translate, translate};
use super::program::DeviceOpts;
use super::splice::Gates;
use super::surfaces::Surfaces;
use super::tokens::Sizes;

type Lines = Vec<(bool, String)>;

#[derive(Default)]
struct Fake {
    engine: Vec<(&'static str, String)>,
    over: Vec<(&'static str, String)>,
    hosts: bool,
}

fn chain(engine: &[(&'static str, &str)]) -> Fake {
    Fake { engine: engine.iter().map(|(r, t)| (*r, t.to_string())).collect(), hosts: true, ..Fake::default() }
}

impl Source for Fake {
    fn shd(&mut self, resref: &str) -> Lookup {
        self.over.iter().find(|(r, _)| *r == resref).map_or(Lookup::Absent, |(_, t)| Lookup::Text(t.clone()))
    }

    fn engine(&mut self, resref: &str) -> Option<String> {
        self.engine.iter().find(|(r, _)| *r == resref).map(|(_, t)| t.clone())
    }

    fn gates(&mut self) -> Gates {
        Gates { bridge: true, host: self.hosts, stub: false }
    }
}

const STOCK_V: &str = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nvoid main()\n{\n    ApplyStandardShader();\n}\n";
const STOCK_F: &str = "#define SHADER_TYPE 2\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    \
                       SetupStandardShaderInputs();\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n";
const OWN_V: &str = "#define SHADER_TYPE 1\n#include \"inc_standard\"\nuniform float fSway;\nvoid main()\n{\n    \
                     ApplyStandardShader();\n    vPosView.x += fSway;\n    gl_Position = m_proj * vec4(vPosView, 1.0);\n}\n";
const OWN_F: &str = "#define SHADER_TYPE 2\n#include \"inc_standard\"\nuniform float fGain;\nvoid main()\n{\n    \
                     FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    FragmentColor.rgb *= fGain;\n    \
                     ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n";

fn names<'a>(vs: &'a str, fs: &'a str) -> Names<'a> {
    Names { vs, fs, native: (false, false), cover: false }
}

fn go(n: Names, c: &mut Fake) -> (Read, Vec<String>) {
    let mut log = Lines::new();
    let r = read(n, true, &Sizes::new(), c, &mut log);
    (r, log.into_iter().map(|(_, l)| l).collect())
}

fn pair(n: Names, c: &mut Fake) -> Pair {
    match go(n, c) {
        (Read::Pair(p), _) => p,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_pair_is_hosted_in_the_lit_stages() {
    let mut c = chain(&[("v", OWN_V), ("f", OWN_F)]);
    let p = pair(names("v", "f"), &mut c);
    assert!(p.vs.contains("---- content vertex stage v\n") && p.fs.contains("---- content stage f\n") && p.deferred);
    assert!(p.vs.contains("#version 460 core\n#define CX_BINDLESS 1\n"), "a vertex half samples by handle");
    let lanes: Vec<_> = p.fragment.as_ref().unwrap().params.iter().map(|x| (x.name.as_str(), x.lane)).collect();
    assert_eq!(lanes, [("fSway", 0), ("fGain", 1)], "one row for the two halves");
    assert_eq!(p.vertex.as_ref().unwrap().params.len(), 1);
    assert!(!p.fs.contains("CX_NATIVE 1"));
    let mut c = chain(&[("cx_v", OWN_V), ("cx_f", OWN_F)]);
    let p = pair(Names { native: (false, true), ..names("cx_v", "cx_f") }, &mut c);
    let defines = |t: &str| t.contains("#define CX_NATIVE 1\n");
    assert_eq!((defines(&p.vs), defines(&p.fs)), (false, true));
}

#[test]
fn a_half_that_adds_nothing_is_the_lit_stages_own() {
    let mut c = chain(&[("v", STOCK_V), ("f", STOCK_F), ("own", OWN_F)]);
    assert_eq!(go(names("v", "f"), &mut c), (Read::Plain, Vec::new()));
    let p = pair(names("v", "own"), &mut c);
    assert!(p.vertex.is_none() && p.fragment.is_some());
    assert!(!p.vs.contains("content vertex stage v\n") && !p.vs.contains("GL_ARB_bindless_texture"));
}

#[test]
fn a_pair_that_cannot_run_says_why() {
    let mut c = chain(&[("v", STOCK_V), ("f", OWN_F), ("empty", "float f;\n")]);
    let why = |n, c: &mut Fake| match go(n, c).0 {
        Read::Refused(why) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(why(names("v", "gone"), &mut c), "gone.shd is not in the resource chain");
    assert_eq!(why(names("gone", "gone2"), &mut c), "gone.shd is not in the resource chain");
    let (r, said) = go(names("v", "empty"), &mut c);
    let Read::Refused(w) = r else { panic!("it has no main") };
    assert!(said.contains(&format!("Alloy content pair v/empty: empty.shd cannot run under Alloy -- {w}")), "{said:?}");
    // a server's lit stage from before there were hosts
    let own = super::source::get("cx_ownlit_fs.glsl", &mut Lines::new());
    c.over.push(("cx_ownlit_fs", own.replace("cx_host_f", "cx_no_host")));
    assert!(why(names("v", "f"), &mut c).starts_with("the lit stage in use carries no cx_host_f region"));
    c.over.clear();
    c.hosts = false;
    assert_eq!(why(names("v", "f"), &mut c), "its halves did not translate (the lines above say why)");
}

#[test]
fn a_pair_read_with_no_host_keeps_the_stubs() {
    let mut c = chain(&[("v", OWN_V), ("f", OWN_F)]);
    let Read::Pair(p) = read(names("v", "f"), false, &Sizes::new(), &mut c, &mut Lines::new()) else { panic!("it is read") };
    assert!(p.vertex.is_none() && p.fragment.is_none());
    assert!(p.vs.contains("bool CxHostVertex(CxDraw d, int id, int bb) { return false; }"));
    assert!(p.fs.contains("bool CxHostSurface(int feat) { return false; }"));
}

#[test]
fn each_variant_compiles_under_its_own_defines() {
    let (vs, fs) = ("#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n",
                    "#version 460 core\n#define CX_SUN_SOFT 1\nout vec4 o;\nvoid main() { o = vec4(gl_FragCoord.z); }\n");
    let of = |v| translate(vs, fs, v, Surfaces::Any, "", DeviceOpts::default()).expect("it has no images");
    let defines = |t: &str| {
        t.lines().filter_map(|l| l.strip_prefix("#define CX_")).map(String::from).collect::<Vec<_>>()
    };
    let all: Vec<_> = Variant::ALL.map(|v| (defines(&of(v).vs), defines(&of(v).fs))).into();
    let want: [(&[&str], &[&str]); 7] = [
        (&[], &["BLENDED_LIT 1", "NO_HOT 1"]),
        (&[], &["DEFERRED 1", "GBUF_OUT 1", "SUN_SOFT 1"]),
        (&[], &["DEPTH_ONLY 1", "SUN_SOFT 1"]),
        (&["CAST 1"], &["CAST 1", "DEPTH_ONLY 1", "SUN_SOFT 1"]),
        (&["CAST_LAYER 1"], &["CAST 1", "DEPTH_ONLY 1", "SUN_SOFT 1"]),
        (&[], &["DECAL_WRITE 1", "SUN_SOFT 1"]),
        (&[], &["DEFERRED_SUN 1", "DEFERRED 1", "GBUF_OUT 1"]),
    ];
    for (at, ((v, f), (wv, wf))) in all.iter().zip(want).enumerate() {
        assert_eq!((v.as_slice(), f.as_slice()), (&wv.iter().map(|s| s.to_string()).collect::<Vec<_>>()[..],
                                                  &wf.iter().map(|s| s.to_string()).collect::<Vec<_>>()[..]), "variant {at}");
    }
    // a shadow map keeps GL's depth and no wash batch draws into it; every one is compiled exactly
    let pulled: Vec<bool> = Variant::ALL.iter().map(|&v| of(v).vs.contains("gl_Position.z += uPull")).collect();
    assert_eq!(pulled, [true, true, true, false, false, true, true]);
    assert!(Variant::ALL.iter().all(|&v| of(v).fs.contains("#pragma cx_exact_arithmetic")));
    assert_eq!([4, 5, 6, 7].map(Variant::of), [Some(Variant::CasterLayer), Some(Variant::Decal), Some(Variant::DeferredNoSun), None]);
}

#[test]
fn a_twin_that_fills_the_g_buffer_is_cut_and_no_other() {
    let (vs, fs) = ("#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n", "#version 460 core\nvoid main() { }\n");
    for v in Variant::ALL {
        for on in Surfaces::CUTS {
            let t = translate(vs, fs, v, on, "", DeviceOpts::default()).expect("it has no images");
            let cut = t.fs.contains("#define CX_NO_STAINS 1\n");
            assert_eq!((cut, v.takes(on)), (matches!(v, Variant::Deferred | Variant::DeferredNoSun), cut), "{v:?} {on:?}");
        }
    }
}

#[test]
fn a_native_stages_images_take_units_past_the_worlds() {
    let list = images("0cxA\n3cxB\n\n");
    assert_eq!(list.iter().map(|i| (i.name, i.history, i.volume)).collect::<Vec<_>>(), [("cxA", false, false), ("cxB", true, true)]);
    let vs = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";
    let fs = "#version 460 core\nuniform sampler2D cxA;\nout vec4 o;\nvoid main() { o = texture(cxA, vec2(0.0)); }\n";
    let t = translate(vs, fs, Variant::Forward, Surfaces::Any, "0cxA\n", DeviceOpts::default()).unwrap();
    assert!(t.opaques.iter().any(|o| o.name == "cxA" && o.binding == 36));
    let wrong = translate(vs, fs, Variant::Forward, Surfaces::Any, "2cxA\n", DeviceOpts::default());
    assert_eq!(wrong.err(), Some(NoProgram("`cxA` is declared 2D but its cx_image is 3d".into())));
}

const SKY_F: &str = "uniform float fSkyGain;\nvoid main() { gl_FragColor = vec4(fSkyGain); }\n";
const SKY_V: &str = "#include \"inc_standard\"\nuniform float fTurn;\nvoid main() { ApplyStandardShader(); vPosView.x += fTurn; }\n";

fn a_sky(n: Names, c: &mut Fake) -> (Option<Sky>, Vec<String>) {
    let mut log = Lines::new();
    let s = sky(n, &Sizes::new(), c, &mut log);
    (s, log.into_iter().map(|(_, l)| l).collect())
}

#[test]
fn a_sky_is_hosted_in_the_skys_stages() {
    let mut c = chain(&[("sv", SKY_V), ("sf", SKY_F)]);
    let s = a_sky(names("sv", "sf"), &mut c).0.expect("both are there");
    assert!(s.vs.contains("---- content vertex stage sv\n") && s.fs.contains("// $VANILLA-SKY sf sv\n") && s.refused.is_none());
    assert_eq!(s.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["fTurn", "fSkyGain"]);
    let t = sky_translate(&s, "", DeviceOpts::default()).unwrap();
    assert!(t.error.is_none() && t.fs.contains("#pragma cx_exact_arithmetic") && !t.vs.contains("gl_Position.z += uPull"));
    // either half may be the stock one
    let s = a_sky(names("", "sf"), &mut c).0.unwrap();
    assert!(!s.vs.contains("CxHostVertex") && s.fs.contains("// $VANILLA-SKY sf\n"));
    let s = a_sky(names("sv", ""), &mut c).0.unwrap();
    assert!(s.fs.contains("// stock sky fragment\n") && s.fs.contains("CxVanOut = CxWholeTexel * vec4(uTint, 1.0);"));
    assert_eq!(s.params.len(), 1);
}

#[test]
fn a_sky_that_covers_the_view_reads_no_mesh() {
    let mut c = chain(&[("sf", SKY_F)]);
    // an override of the dome's vertex stage is not the cover's
    let own = super::source::get("cx_own_vs.glsl", &mut Lines::new());
    c.over.push(("cx_own_vs", own + "// MINE\n"));
    let dome = a_sky(names("", "sf"), &mut c).0.unwrap();
    let (cover, said) = a_sky(Names { cover: true, ..names("", "sf") }, &mut c);
    let cover = cover.unwrap();
    assert!(said.iter().all(|l| !l.contains("override")), "{said:?}");
    assert!(dome.vs.contains("in vec3 aPos;") && dome.vs.contains("CxDrawBuf"));
    assert!(cover.vs.contains("gl_VertexID") && !cover.vs.contains("aPos") && !cover.vs.contains("CxDrawBuf") && !cover.vs.contains("MINE"));
    assert_eq!((cover.fs, cover.params), (dome.fs, dome.params), "the fragment half is the same stage");
    let t = sky_translate(&Sky { vs: cover.vs, fs: String::from("#version 460 core\nin vec3 vWorld;\nout vec4 o;\nvoid main() { o = vec4(vWorld, 1.0); }\n"),
                                 ..Sky::default() }, "", DeviceOpts::default()).unwrap();
    assert!(t.error.is_none(), "{:?}", t.error);
}

#[test]
fn a_sky_that_cannot_be_drawn_says_so() {
    let mut c = chain(&[("sf", SKY_F), ("bad", "float f;\n")]);
    assert_eq!(a_sky(names("", ""), &mut c), (None, Vec::new()));
    assert_eq!(a_sky(names("", "a_name_past_sixteen"), &mut c), (None, Vec::new()));
    let (s, said) = a_sky(names("gone", "sf"), &mut c);
    assert!(s.is_none() && said.len() == 1 && said[0].starts_with("SkyStage: gone.shd is not in the resource chain"));
    let s = a_sky(names("", "bad"), &mut c).0.expect("it is there");
    assert!(s.refused.is_some() && s.params.is_empty());
    assert_eq!(sky_translate(&s, "", DeviceOpts::default()).err().map(|w| w.0), s.refused);
}

#[test]
fn an_override_that_cannot_host_a_sky_gives_way() {
    let get = |r: &str| super::source::get(&format!("{r}.glsl"), &mut Lines::new());
    let (lit, own, fs) = (get("cx_ownlit_vs"), get("cx_own_vs"), get("cx_sky_fs"));
    let with = |r: &'static str, t: String, n: Names| {
        let mut c = chain(&[("sv", SKY_V), ("sf", SKY_F)]);
        c.over.push((r, t));
        let (s, said) = a_sky(n, &mut c);
        let plain = a_sky(n, &mut chain(&[("sv", SKY_V), ("sf", SKY_F)])).0;
        (s == plain, said.into_iter().find(|l| l.contains("override")).unwrap_or_default())
    };
    let both = names("sv", "sf");
    let label = "AlloyRenderer sky program (sv/sf): the ";
    let (same, said) = with("cx_ownlit_vs", lit.replace("cx_host_v", "cx_no_host"), both);
    assert!(same && said.starts_with(&[label, "cx_ownlit_vs override carries no cx_host_v region"].concat()), "{said}");
    let (same, said) = with("cx_ownlit_vs", "void main() { int i = gl_DrawID; }\n".into(), both);
    assert!(same && said.starts_with(&[label, "cx_ownlit_vs override breaks vertex host contracts"].concat()), "{said}");
    let (same, said) = with("cx_own_vs", "void main() { int i = gl_DrawID; }\n".into(), names("", "sf"));
    assert!(same && said.contains("(sf): the cx_own_vs override does not declare the per-draw record"), "{said}");
    let (same, said) = with("cx_sky_fs", fs.replace("$SKYFS$", "x"), both);
    assert!(same && said.starts_with(&[label, "cx_sky_fs override carries no whole-stage region"].concat()), "{said}");
    // one that keeps the contracts is taken
    for (r, t, n) in [("cx_ownlit_vs", lit, both), ("cx_own_vs", own, names("", "sf")), ("cx_sky_fs", fs, both)] {
        let (same, said) = with(r, t + "// MINE\n", n);
        assert!(!same && said.is_empty(), "{r}: {said}");
    }
}
