use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::content::{Half, Stage, translate};
use crate::alloy::core::types::BuildVersion;

type Lines = Vec<(bool, String)>;

/// A fragment half with `body` after its lighting call.
fn half(body: &str) -> Half {
    let stage = format!(
        "#include \"inc_standard\"\nuniform sampler2D texUnit3;\nuniform sampler2D texUnit7;\nvoid main()\n{{\n    \
         FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n{body}\n}}\n"
    );
    let s = Stage {
        resref: "cut",
        fragment: true,
        env: "",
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
