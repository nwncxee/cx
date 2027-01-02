use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::content::{Half, Stage, translate};
use crate::alloy::core::types::BuildVersion;
use crate::alloy::db::kind;

type Lines = Vec<(bool, String)>;

/// A fragment half with `body` after its lighting call.
fn half(body: &str) -> Half {
    half_in("", "", body)
}

/// ...and `ahead` in front of it, in the environment `env`.
fn half_in(env: &str, ahead: &str, body: &str) -> Half {
    let stage = format!(
        "#include \"inc_standard\"\nuniform sampler2D texUnit3;\nuniform sampler2D texUnit7;\nvoid main()\n{{\n    \
         FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n{ahead}    ApplyStandardShader();\n{body}\n}}\n"
    );
    let s = Stage {
        resref: "cut",
        fragment: true,
        env,
        defs: "",
        ahead: "",
        build: BuildVersion::default(),
        vertex: None,
        partner: "",
        sky: false,
        model_view: false,
    };
    let half = translate(&s, &mut |name| (name == "cut").then(|| stage.to_string()), &mut Lines::new());
    assert_eq!(half.refused, None, "{body}");
    half
}

const CUT: &str = "    gl_FragColor = vec4(FragmentColor.rgb, texture2D(texUnit3, vTexCoords.xy).r);\n    \
                   if (texture2D( texUnit3 , vTexCoords.xy, -1.0).r < 0.6) discard;";

#[test]
fn a_map_a_stage_cuts_on_reads_white_where_none_is_bound() {
    let h = half(CUT);
    assert!(h.host.contains("vec4(FragmentColor.rgb, CxCutMap3(vTexCoords.xy).r)"), "{}", h.host);
    assert!(h.host.contains("if (CxCutMap3(vTexCoords.xy, -1.0).r < 0.6) discard;"), "{}", h.host);
    assert_eq!(h.host.matches("vec4 CxCutMap3(vec2 uv").count(), 2);
    assert!(h.host.contains("texture3Bound == 0 && textureSize(texUnit3, 0) == ivec2(1)"), "an unlit part has no flags");
    assert!(!h.host.contains("CxCutMap1"), "a unit the stage never reads has no function");
    assert!(h.cuts && h.post && h.alpha_post && h.sets_alpha && !h.forward_only(), "{}", h.route());
}

/// The G-buffer keeps its last target for a sheen a pixel has of its own, and not for a coat, which G0 holds already.
#[test]
fn a_stage_says_which_layers_it_sets() {
    const ENV: &str = "vec3 cxSheenColor;\nfloat cxClearcoat;\n#define CX_LAYERS 1\nfloat cxStrandSecond;\n#define CX_STRANDS 1\n";
    const SET: &str = "#ifdef CX_LAYERS\n    cxSheenColor = vec3(1.0);\n#else\n    FragmentColor.r = 0.5;\n#endif\n";
    let sheen = half_in(ENV, SET, "");
    assert!(sheen.host.contains("#define CX_CONTENT_SHEEN 1\n") && !sheen.host.contains("CX_CONTENT_COAT"), "{}", sheen.host);
    assert!(sheen.kinds() == kind::bit(kind::CLOTH) && !sheen.forward_only() && !sheen.host.contains("FragmentColor.r = 0.5;"), "{}", sheen.host);
    let coat = half_in(ENV, "    cxClearcoat = 1.0;\n", "");
    assert!(coat.host.contains("#define CX_CONTENT_COAT 1\n") && coat.caps != 0 && coat.kinds() == 0, "{}", coat.host);
    let strand = half_in(ENV, "    cxStrandSecond = 1.0;\n", "");
    assert!(strand.host.contains("#define CX_CONTENT_STRAND 1\n") && strand.kinds() == kind::bit(kind::STRAND), "{}", strand.host);
    assert!(!strand.host.contains("CX_CONTENT_SHEEN") && !strand.host.contains("CX_CONTENT_COAT"), "{}", strand.host);
    let skin = half_in("float cxSkin;\nfloat cxThinness;\n#define CX_SKIN 1\n", "#ifdef CX_SKIN\n    cxSkin = 1.0;\n#endif\n", "");
    assert!(skin.host.contains("#define CX_CONTENT_SKIN 1\n") && skin.kinds() == kind::bit(kind::SKIN) && !skin.forward_only(), "{}", skin.host);
    for (env, ahead) in [("", SET), (ENV, "")] {
        let h = half_in(env, ahead, "");
        assert!(h.caps == 0 && h.kinds() == 0 && !h.host.contains("CX_CONTENT_SHEEN"), "{}", h.host);
    }
    assert!(half_in("", SET, "").host.contains("FragmentColor.r = 0.5;"), "an older environment takes the stock branch");
}

#[test]
fn a_read_that_asks_first_or_cuts_nothing_is_left_as_written() {
    for body in [
        "    float a = 1.0;\n    if (texture3Bound == 1) a = texture2D(texUnit3, vTexCoords.xy).r;\n    if (a < 0.6) discard;",
        "    gl_FragColor = vec4(texture2D(texUnit3, vTexCoords.xy).rgb, 1.0);",
        "    gl_FragColor = FragmentColor + texture2D(texUnit3, vTexCoords.xy);\n    if (gl_FragColor.a < 0.6) discard;",
        "    gl_FragColor.rgb += texture2D(texUnit3, vTexCoords.xy).rgb;\n    if (gl_FragColor.a < 0.6) discard;",
        "    if (texture2D(texUnit7, vTexCoords.xy).r < 0.6) discard;",
        "    // discard\n    gl_FragColor = vec4(FragmentColor.rgb, texture2D(texUnit3, vTexCoords.xy).r);",
    ] {
        let h = half(body);
        assert!(!h.host.contains("CxCutMap") && h.host.contains("texture2D(texUnit"), "{body}\n{}", h.host);
    }
}
