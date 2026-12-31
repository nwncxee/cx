use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::edits::{SUN_SOFT, after_version, bindless, instanced, without_sun_soft};
use super::overrides::{Lookup, Source};
use super::program::{DeviceOpts, IDS, Id, Key, NO_FAR, NO_SWAY, Opts, ResolvedText, Variant, resolve, translate};
use super::source::get;
use super::surfaces::Surfaces;
use super::tokens::Sizes;
use super::units::Units;

type Lines = Vec<(bool, String)>;

/// A chain that holds one override and remembers what it was asked for, a repeat counted once.
#[derive(Default)]
struct Chain {
    over: Option<(&'static str, String)>,
    asked: Vec<String>,
    kept: Option<(String, String)>,
}

impl Chain {
    fn of(resref: &'static str, text: &str) -> Self {
        Self { over: Some((resref, text.into())), ..Default::default() }
    }
}

impl Source for Chain {
    fn shd(&mut self, resref: &str) -> Lookup {
        if !self.asked.iter().any(|a| a == resref) {
            self.asked.push(resref.into());
        }
        match &self.over {
            Some((r, t)) if *r == resref => Lookup::Text(t.clone()),
            _ => Lookup::Absent,
        }
    }

    fn lit_pair(&mut self) -> Option<(String, String)> {
        self.kept.clone()
    }

    fn keep_lit_pair(&mut self, vs: &str, fs: &str) {
        self.kept = Some((vs.into(), fs.into()));
    }
}

fn sizes() -> Sizes {
    Sizes { cluster_cap: 64, sort_cap: 64, dyn_spheres: 16, cubes: 32, group: 8, ..Sizes::new() }
}

fn text(id: Id, embedded: bool, chain: &mut Chain) -> Result<ResolvedText, &'static str> {
    let key = Key { id, variant: Variant::PLAIN };
    resolve(key, Opts { embedded, quiet: false, sizes: &sizes() }, chain, &mut Lines::new())
}

fn own(resref: &str) -> String {
    get(&[resref, ".glsl"].concat(), &mut Lines::new())
}

#[test]
fn ids_are_their_numbers() {
    for (n, id) in IDS.iter().enumerate() {
        assert_eq!(*id as usize, n);
        assert_eq!(Id::of(n as u32), Some(*id));
    }
    assert_eq!(Id::of(IDS.len() as u32), None);
    assert_eq!(Id::Halos as u32, 30);
    assert_eq!(Variant::of(0xff), Some(Variant::PLAIN));
    assert_eq!(Variant::of(1), None);
}

/// Written out from what each draws: those with a wash's colour or blended depth, and the highlight mask and glow
/// occluder that test against its depth.
const PULLED: [Id; 12] = [
    Id::Fullbright,
    Id::Lit,
    Id::LitDeferred,
    Id::LitDeferredNoSun,
    Id::LitDeferredNoSoft,
    Id::LitBlended,
    Id::LitOitFoliage,
    Id::DepthFeat,
    Id::FullbrightGlow,
    Id::LitGlow,
    Id::HighlightMask,
    Id::GlowOcclude,
];

#[test]
fn every_program_resolves_and_translates() {
    let mut chain = Chain::default();
    for id in IDS.into_iter().filter(|i| *i != Id::ContentLit) {
        let t = text(id, false, &mut chain).unwrap();
        assert!(!t.fell_back, "{id:?}");
        // off the resource chain a program is its shipped text
        assert_eq!(text(id, true, &mut chain).unwrap(), t, "{id:?}");
        let v = translate(Key { id, variant: Variant::PLAIN }, &t, DeviceOpts::default());
        assert_eq!(v.error, None, "{id:?}");
        let mesh = matches!(id, Id::RainMesh | Id::SnowMesh);
        assert_eq!((v.vs.is_empty(), v.ts.is_empty(), v.ms.is_empty()), (mesh, !mesh, !mesh), "{id:?}");
        assert_eq!(v.vs.contains("cxPullMain();"), PULLED.contains(&id), "{id:?}");
    }
}

/// What a stage hands on arrives where the next one looks for it. A location is given to each declaration as it is written, in
/// whichever arm of an `#ifdef`: a varying declared in two has two, and the far arm's blades were lit by zeroes.
#[test]
fn a_varying_has_one_place() {
    let places = |s: &str, storage: &str| -> Vec<(String, String)> {
        let mut v = Vec::new();
        for d in s.split("location = ").skip(1) {
            let (at, rest) = d.split_once(')').unwrap();
            let words: Vec<&str> = rest.split(';').next().unwrap().split_whitespace().collect();
            if words.contains(&storage) {
                v.push((words.last().unwrap().split('[').next().unwrap().to_string(), at.to_string()));
            }
        }
        v
    };
    let mut linked = 0;
    for id in IDS {
        let t = text(id, true, &mut Chain::default()).unwrap();
        let v = translate(Key { id, variant: Variant::PLAIN }, &t, DeviceOpts::default());
        if v.vs.is_empty() {
            continue;
        }
        let (outs, ins) = (places(&v.vs, "out"), places(&v.fs, "in"));
        for (n, (name, at)) in outs.iter().enumerate() {
            assert!(outs[..n].iter().all(|(other, was)| other != name || was == at), "{id:?}: {name} is handed on in two places");
        }
        for (name, at) in &ins {
            if let Some((_, from)) = outs.iter().find(|(other, _)| other == name) {
                assert_eq!(from, at, "{id:?}: {name}");
                linked += 1;
            }
        }
    }
    assert!(linked > 100, "{linked}");
}

#[test]
fn a_program_asks_for_its_stages_then_their_libraries() {
    for (id, first) in [
        (Id::Fullbright, &["cx_own_vs", "cx_own_fs"][..]),
        (Id::DepthFeat, &["cx_ownlit_vs", "cx_ownlit_fs"]),
        (Id::GrassBladeMotion, &["cx_gblade_vs", "cx_gblade_fs"]),
        (Id::RainMotion, &["cx_weather_vs", "cx_rain_fs"]),
        (Id::RainMesh, &["cx_wx_task"]),
        (Id::StormSky, &["cx_stormsky_f"]),
        (Id::Beams, &[]),
    ] {
        let mut chain = Chain::default();
        text(id, false, &mut chain).unwrap();
        assert_eq!(chain.asked[..first.len().min(chain.asked.len())], *first, "{id:?}");
        let mut chain = Chain::default();
        text(id, true, &mut chain).unwrap();
        assert!(chain.asked.is_empty(), "{id:?}: {:?}", chain.asked);
    }
}

#[test]
fn the_lit_pair_is_read_once_a_module() {
    let mut chain = Chain::default();
    let lit = text(Id::Lit, false, &mut chain).unwrap();
    assert!(!core::mem::take(&mut chain.asked).is_empty());
    assert_eq!(text(Id::Lit, false, &mut chain).unwrap(), lit);
    let pair = text(Id::ContentLit, false, &mut chain).unwrap();
    assert_eq!(Some((pair.vs, pair.fs)), chain.kept);
    assert!(chain.asked.is_empty());
}

#[test]
fn an_override_of_the_lit_stage_keeps_its_own_samplers() {
    let over = own("cx_ownlit_fs");
    let t = text(Id::ContentLit, false, &mut Chain::of("cx_ownlit_fs", &over)).unwrap();
    assert!(t.fs.contains("uniform sampler2D uTex;"));
    let stock = text(Id::ContentLit, false, &mut Chain::default()).unwrap();
    assert!(!stock.fs.contains("uniform sampler2D uTex;") && stock.fs.contains("CxTexH"));
}

#[test]
fn lit_variants_carry_their_defines() {
    let fs = |id| text(id, true, &mut Chain::default()).unwrap().fs;
    let has = |id, on: &[&str], off: &[&str]| {
        let t = fs(id);
        assert!(on.iter().all(|d| t.contains(&["#define ", d, "\n"].concat())), "{id:?}");
        assert!(off.iter().all(|d| !t.contains(&["#define ", d, "\n"].concat())), "{id:?}");
        t.contains(SUN_SOFT)
    };
    assert!(has(Id::Lit, &[], &["CX_DEFERRED 1", "CX_GLOW_WRITE 1"]));
    assert!(has(Id::LitDeferred, &["CX_DEFERRED 1", "CX_GBUF_OUT 1"], &["CX_DEFERRED_SUN 1"]));
    assert!(!has(Id::LitDeferredNoSun, &["CX_DEFERRED 1", "CX_GBUF_OUT 1", "CX_DEFERRED_SUN 1"], &[]));
    assert!(!has(Id::LitDeferredNoSoft, &["CX_DEFERRED 1", "CX_GBUF_OUT 1"], &["CX_DEFERRED_SUN 1"]));
    assert!(!has(Id::LitBlended, &["CX_NO_HOT 1", "CX_BLENDED_LIT 1"], &["CX_GLOW_WRITE 1"]));
    assert!(!has(Id::Glass, &["CX_NO_HOT 1", "CX_BLENDED_LIT 1", "CX_GLASS 1"], &["CX_GLOW_WRITE 1"]));
    assert!(!has(Id::LitGlow, &["CX_NO_HOT 1", "CX_BLENDED_LIT 1", "CX_GLOW_WRITE 1"], &[]));
    assert!(!has(Id::LitOitFoliage, &["CX_OIT_FOLIAGE 1"], &["CX_BLENDED_LIT 1"]));
    assert!(has(Id::Decal, &["CX_DECAL_WRITE 1"], &[]));
}

/// A cut is the program's own text under the defines that say what it lacks, an author's as well as ours, and declares
/// what the whole one does: the shim fills and binds both alike.
#[test]
fn a_program_is_cut_from_its_own_text() {
    let over = own("cx_ownlit_fs").replace("void main()", "// a server's\nvoid main()");
    for id in [Id::LitDeferred, Id::LitDeferredNoSun, Id::LitDeferredNoSoft] {
        for mut chain in [Chain::default(), Chain::of("cx_ownlit_fs", &over)] {
            let whole = text(id, false, &mut chain).unwrap();
            let declared = translate(Key { id, variant: Variant::PLAIN }, &whole, DeviceOpts::default());
            for on in Surfaces::CUTS.into_iter().filter(|&on| id.takes(on)) {
                let key = Key { id, variant: Variant { on, ..Variant::PLAIN } };
                let opts = Opts { embedded: false, quiet: false, sizes: &sizes() };
                let t = resolve(key, opts, &mut chain, &mut Lines::new()).unwrap();
                assert_eq!((&t.vs, &t.fs), (&whole.vs, &on.cut(&whole.fs)), "{key:?}");
                assert!(t.fs.contains("#define CX_NO_STAINS 1\n"), "{key:?}");
                let cut = translate(key, &t, DeviceOpts::default());
                assert_eq!((&cut.error, &cut.loose, &cut.opaques), (&None, &declared.loose, &declared.opaques), "{key:?}");
            }
        }
    }
}

#[test]
fn a_program_is_asked_for_by_two_words() {
    let on = |id: Id, word| Key::of(id as u32, word).map(|k| (k.id, k.variant.on));
    assert_eq!(on(Id::Water, 0xff), Some((Id::Water, Surfaces::Any)));
    assert_eq!(on(Id::LitDeferredNoSun, 0x1ff), Some((Id::LitDeferredNoSun, Surfaces::Dry)));
    assert_eq!(on(Id::LitDeferred, 0x3ff), Some((Id::LitDeferred, Surfaces::Snow)));
    // no text for it, no such surfaces, no such attachments, no such program
    assert_eq!([on(Id::Water, 0x1ff), on(Id::LitDeferred, 0x1ff), on(Id::Lit, 0x4ff), on(Id::Lit, 1)], [None; 4]);
    assert_eq!(Key::of(9999, 0xff), None);
}

/// The dome's records have no handle row, so it has no map to read; an override of one half written before the shipped pair
/// reflected would be handed half an interface.
#[test]
fn an_unlit_program_reflects_when_both_halves_can() {
    let on = |t: &str| t.contains("#define CX_UNLIT_ENV 1\n");
    let of = |id, chain: &mut Chain| text(id, false, chain).unwrap();
    for id in [Id::Fullbright, Id::FullbrightGlow] {
        let t = of(id, &mut Chain::default());
        assert!(on(&t.vs) && on(&t.fs) && !t.fs.contains("uniform sampler2D uFlowTex;"), "{id:?}");
        for half in ["cx_own_vs", "cx_own_fs"] {
            let old = own(half).replace("CX_UNLIT_ENV", "CX_NOBODY_SETS_THIS");
            let t = of(id, &mut Chain::of(half, &old));
            assert!(!on(&t.vs) && !on(&t.fs), "{id:?} under an older {half}");
            assert_eq!(translate(Key { id, variant: Variant::PLAIN }, &t, DeviceOpts::default()).error, None, "{id:?} under an older {half}");
        }
    }
    let dome = of(Id::SkyDome, &mut Chain::default());
    assert!(!on(&dome.vs) && !on(&dome.fs));
}

#[test]
fn a_contract_an_override_breaks_brings_the_shipped_pair_back() {
    let glow = |r: &str| after_version(&own(r), "// CxRevert\n");
    for (id, resref, over) in [
        (Id::Grass, "cx_grass_fs", glow("cx_grass_fs")),
        (Id::Grass, "cx_grass_fs", own("cx_grass_fs").replace("uTex", "uOther")),
        (Id::GrassBladeDepth, "cx_gblade_fs", glow("cx_gblade_fs")),
        (Id::Halos, "cx_halo_vs", own("cx_halo_vs").replace("gl_BaseInstance + gl_InstanceID", "gl_InstanceID")),
        (Id::Halos, "cx_halo_fs", own("cx_halo_fs").replace("uniform sampler2D uFlare;", "")),
    ] {
        assert!(!text(id, false, &mut Chain::default()).unwrap().fell_back, "the shipped {id:?} pair passes its own guard");
        assert_ne!(over, own(resref), "{id:?}: the override changes the stage");
        let t = text(id, false, &mut Chain::of(resref, &over)).unwrap();
        assert!(t.fell_back, "{id:?}");
        assert!(!t.fs.contains("CxRevert\n"), "{id:?}");
    }
    assert_eq!(
        text(Id::Halos, false, &mut Chain::of("cx_halo_vs", "#version 460 core\nvoid main() { }\n")).unwrap().vs,
        text(Id::Halos, true, &mut Chain::default()).unwrap().vs
    );
}

#[test]
fn a_velocity_program_wants_last_frames_blade() {
    let bare = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";
    assert_eq!(text(Id::GrassMotion, false, &mut Chain::of("cx_grass_vs", bare)), Err(NO_SWAY));
    assert!(text(Id::GrassDepth, false, &mut Chain::of("cx_grass_vs", bare)).is_ok());
    assert!(text(Id::GrassMotion, true, &mut Chain::of("cx_grass_vs", bare)).is_ok());
    assert!(text(Id::GrassMotion, false, &mut Chain::default()).is_ok());
    assert!(text(Id::GrassBladeMotion, false, &mut Chain::default()).is_ok());
}

/// The far blades' program is the shipped pair's far arm, and no program at all under a stage without one. Oracle: the far
/// arm hands the light on from the vertex, so no colour of the ramp leaves it.
#[test]
fn far_blades_are_lit_by_their_tuft_or_drawn_as_near_ones() {
    let far = text(Id::GrassBladeFar, false, &mut Chain::default()).unwrap();
    assert!(far.vs.contains("#define CX_GRASS_FAR 1\n") && far.fs.contains("#define CX_GRASS_FAR 1\n") && !far.fell_back);
    let old = own("cx_gblade_fs").replace("CX_GRASS_FAR", "CX_OTHER");
    assert_eq!(text(Id::GrassBladeFar, false, &mut Chain::of("cx_gblade_fs", &old)), Err(NO_FAR));
    assert!(!text(Id::GrassBlade, false, &mut Chain::of("cx_gblade_fs", &old)).unwrap().fell_back);
    // one written for a blade a record counts no tuft out: the shipped pair draws
    let single = own("cx_gblade_vs").replace("uBlades", "uOther");
    assert!(text(Id::GrassBlade, false, &mut Chain::of("cx_gblade_vs", &single)).unwrap().fell_back);
}

/// The grass vertex text keeps no vertex input and reads every attribute its two streams would feed. Oracle: the shipped
/// GLSL, whose declarations are matched and whose reads are kept.
#[test]
fn grass_reads_its_records_by_instance() {
    let (cards, blades) = (instanced(&own("cx_grass_vs")), instanced(&own("cx_gblade_vs")));
    assert!([" in vec4 iPos;", " in vec3 aPos;", " in vec2 aUV;"].iter().all(|d| !cards.contains(d)));
    assert!(!blades.contains(" in vec4 iNrm;"));
    assert!(blades.contains("#define iNrm uGrassInst[gl_InstanceIndex * 3 + 2]"));
    assert!(cards.contains("vec3(-1.0, 0.0, 0.0), vec3(1.0, 0.0, 1.0), vec3(1.0, 1.0, 1.0)"));
    assert!(cards.contains("vCellUv = aUV;") && blades.contains("vec3 root = iPos.xyz;"));
    for id in [Id::GrassDepth, Id::GrassMotion, Id::GrassBladeDepth, Id::GrassBladeMotion] {
        assert!(text(id, false, &mut Chain::default()).unwrap().vs.contains("#define CX_GRASS_UNLIT 1\n"), "{id:?}");
    }
    // a declaration cut short, or of another input, stays
    for s in ["layout(location = 5) in vec4 iPos;\n", "layout(location = 0) in vec3 aPos;", "layout(location = é"] {
        assert_eq!(instanced(s), s);
    }
}

#[test]
fn the_bindless_rewrite_wants_both_halves() {
    let (vs, fs) = ("flat out int vDraw;\n", "#version 460 core\nflat in int vDraw;\nuniform sampler2D uTex; // the diffuse\nx\n");
    let out = bindless(vs, fs);
    assert!(out.starts_with("#version 460 core\n#define CX_BINDLESS 1\n#extension GL_ARB_bindless_texture : require\n"));
    assert!(out.ends_with("#define uAoTex sampler2D(CxTexHandle(uTexH[(vDraw << 3) + 7]))\nflat in int vDraw;\nx\n"));
    for (v, f) in [("", fs), (vs, "#version 460 core\nuniform sampler2D uTex;\n"), (vs, "flat in int vDraw;\nuniform sampler2D uTex;\n"), (vs, "x")] {
        assert_eq!(bindless(v, f), f);
    }
}

#[test]
fn the_shipped_stages_take_the_bindless_rewrite_whole() {
    let text = |name: &str| get(name, &mut Lines::new());
    let (lit_vs, lit_fs) = (text("cx_ownlit_v.glsl"), text("cx_ownlit_head.glsl") + &text("cx_material.glsl"));
    let lit = bindless(&lit_vs, &lit_fs);
    assert!(lit.contains("CxTexH") && lit.contains("GL_ARB_bindless_texture"));
    assert!(!lit.contains("uniform sampler2D uTex;") && !lit.contains("uniform sampler2D uAoTex;"));
    // the unlit stage's vertex half forwards the record index for it; without that on either side the bound sampler stays,
    // which is what tells a pass to keep binding the diffuse
    let (vs, fs) = (text("cx_owned_v.glsl"), text("cx_owned_f.glsl"));
    assert_eq!(bindless(&vs, "void main() { }"), "void main() { }");
    let plain = bindless(&vs, &fs);
    assert!(plain.contains("CxTexH") && !plain.contains("uniform sampler2D uTex;"));
    assert!(bindless(&vs, &fs.replace("flat in int vDraw;", "")).contains("uniform sampler2D uTex;"));
    assert!(bindless(&vs.replace("flat out int vDraw;", ""), &fs).contains("uniform sampler2D uTex;"));
}

#[test]
fn the_soft_sun_comes_out_of_the_lit_stage() {
    let lit = get("cx_ownlit_fs.glsl", &mut Lines::new());
    assert!(lit.contains(SUN_SOFT) && !without_sun_soft(&lit).contains(SUN_SOFT));
}

#[test]
fn unit_tables_differ_where_they_should() {
    let [world, grass, sky, halo] = [0, 1, 2, 3].map(|n| Units::of(n).unwrap().table());
    assert_eq!(Units::of(5), None);
    assert_eq!((world["uSunDynShadow"], grass["uSunDynShadow"]), (10, 13));
    assert_eq!((world.get("uFlare"), halo.get("uFlare"), halo.get("uTex")), (None, Some(&0), None));
    let sampled: Vec<u32> = (1..=10).map(|i| sky[&["texUnit", &i.to_string()].concat()]).collect();
    assert_eq!(sampled, [3, 4, 5, 6, 7, 8, 9, 20, 21, 22]);
    assert_eq!(sky["texUnitNoise"], 15);
}
