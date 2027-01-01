use alloc::string::String;
use alloc::vec::Vec;

use super::overrides::{Lookup, Source};
use super::program::DeviceOpts;
use super::slots::StageImage;
use super::splice::Gates;
use super::stage_pass::*;
use super::tokens::Sizes;

/// A chain with an engine file in it, and perhaps the wrapper's override.
struct Chain {
    pass: &'static str,
    wrapper: Option<&'static str>,
}

impl Source for Chain {
    fn shd(&mut self, resref: &str) -> Lookup {
        self.wrapper.filter(|_| resref == WRAPPER).map_or(Lookup::Absent, |t| Lookup::Text(t.into()))
    }

    fn up(&mut self) -> bool {
        true
    }

    fn engine(&mut self, resref: &str) -> Option<String> {
        (resref == "cxdemo_vol").then(|| self.pass.into())
    }

    fn gates(&mut self) -> Gates {
        Gates { bridge: true, host: true, stub: false }
    }
}

const PASS: &str = "layout(local_size_x = 4, local_size_y = SIDE) in;\n#define SIDE 2\n\
                    uniform sampler2D cxHist_prev;\nlayout(rgba16f) uniform writeonly image2D cxHist;\n\
                    void main() { imageStore(cxHist, ivec2(0), texture(cxHist_prev, vec2(0.5))); }\n";

fn text(over: bool, wrapper: Option<&'static str>) -> Option<String> {
    let sizes = Sizes { cluster_cap: 64, sort_cap: 64, dyn_spheres: 16, cubes: 32, group: 8, ..Sizes::new() };
    let mut log: Vec<(bool, String)> = Vec::new();
    resolve("cxdemo_vol", "a pass", over, &sizes, &mut Chain { pass: PASS, wrapper }, &mut log)
}

#[test]
fn the_region_takes_the_passes_own_file_in_either_wrapper() {
    let shipped = text(false, Some("// MINE\n")).unwrap();
    assert!(shipped.contains("imageStore(cxHist") && !shipped.contains("$PASSCS$") && !shipped.contains("MINE"));
    assert_eq!(text(true, None), None, "no override, no text of one");
    let mine = "#version 460 core\n// MINE\n// $VANILLA-MAIN $PASSCS$\nvoid CxVanMain() { }\n// $VANILLA-END\n\
                void main() { CxVanMain(); }\n";
    let over = text(true, Some(mine)).unwrap();
    assert!(over.contains("// MINE") && over.contains("imageStore(cxHist"));
}

#[test]
fn the_stages_images_get_units_or_say_why_not() {
    let src = text(false, None).unwrap();
    let image = |history| [StageImage { name: "cxHist", history, volume: false }];
    let t = translate(&src, &image(true), DeviceOpts::default()).unwrap();
    let at = |name: &str| t.opaques.iter().find(|o| o.name == name).map(|o| o.binding);
    assert_eq!((t.error.clone(), at("cxHist"), at("cxHist_prev")), (None, Some(0), Some(36)));
    assert_eq!(local_size(&t.cs), [4, 2, 1]);
    let why = translate(&src, &image(false), DeviceOpts::default()).unwrap_err();
    assert!(why.contains("cxHist_prev"), "{why}");
}

#[test]
fn a_block_a_pass_is_not_given_is_named() {
    let declares = |block: &str| {
        let cs = ["#version 460 core\nlayout(local_size_x = 1) in;\n", block, "\nuniform vec4 uMine;\nvoid main() { }\n"];
        translate(&cs.concat(), &[], DeviceOpts::default()).unwrap()
    };
    assert_eq!(unfed(&declares("layout(std140, binding = 2) uniform CxEngine { vec4 v; };")), None);
    assert_eq!(unfed(&declares("layout(std140, binding = 7) uniform CxSky { vec4 v; };")), None);
    assert_eq!(unfed(&declares("layout(std140, binding = 5) uniform CxImpulses { vec4 v; };")), Some("CxImpulses"));
    assert_eq!(unfed(&declares("layout(std430, binding = 2) buffer CxLights { vec4 v[]; };")), Some("CxLights"));
}

#[test]
fn the_workgroup_is_read_off_the_text() {
    assert_eq!(local_size("void main() { }"), [1, 1, 1]);
    assert_eq!(local_size("layout(local_size_x=8, local_size_y = 4u, local_size_z = 0) in;"), [8, 4, 1]);
    assert_eq!(local_size("// local_size_x = 9\nlayout(local_size_x = N) in;\n#define N 16\n"), [16, 1, 1]);
    assert_eq!(local_size("layout(local_size_x = 2) in;\nlayout(local_size_x = 3) in;\n"), [3, 1, 1], "the last counts");
    assert_eq!(local_size("layout(local_size_x_id = 3, my_local_size_y = 5, local_size_w = 7) in;"), [1, 1, 1]);
    assert_eq!(local_size("layout(local_size_x = "), [1, 1, 1]);
}
