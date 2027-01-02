extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::*;

#[test]
fn blank_comments_preserves_length_newlines_and_handles_unclosed_and_nul() {
    let src = b"a /* b\nc */ d // e\nf /* unclosed \0 tail";
    let blank = ac_blank_comments(src);
    assert_eq!(blank.len(), src.len());
    for (i, &b) in src.iter().enumerate() {
        if b == b'\n' {
            assert_eq!(blank[i], b'\n');
        }
    }
    assert!(blank.ends_with(b"            "));
    // Unclosed comment in strip_to_space collapses to one space in linear time.
    let s = ac_strip_comments_to_space("a /* b */ c // d\ne /* f");
    assert_eq!(s, "a   c  \ne  ");
}

#[test]
fn parse_build_version_handles_valid_malformed_and_overflow() {
    assert_eq!(
        ac_parse_build_version(b"8193.37-17"),
        BuildVersion {
            version: 8193,
            revision: 37
        }
    );
    assert_eq!(
        ac_parse_build_version(b"99999999999.1"),
        BuildVersion {
            version: 0,
            revision: 0
        }
    );
    assert_eq!(
        ac_parse_build_version(b"8193."),
        BuildVersion {
            version: 0,
            revision: 0
        }
    );
    assert_eq!(
        ac_parse_build_version(b""),
        BuildVersion {
            version: 0,
            revision: 0
        }
    );
}

#[test]
fn keyholing_and_map_slot_bits_match_fixtures() {
    assert_eq!(ac_keyholing_value(b"#define KEYHOLING 0\n"), 0);
    assert_eq!(ac_keyholing_value(b"#define KEYHOLING 99999999999\n"), i32::MAX);
    assert_eq!(ac_keyholing_value(b"void main() {}"), -1);
    assert_eq!(
        ac_map_slot_bits(b"#define NORMAL_MAP 1\n#define SPECULAR_MAP 1\n"),
        MAP_BIT_NORMAL | MAP_BIT_SPEC
    );
    assert_eq!(
        ac_map_slot_bits(b"#define NORMAL_MAP 1\n#define NORMAL_MAP 0\n"),
        0
    );
}

#[test]
fn writes_alpha_and_keeps_alpha_survive_hostile_inputs() {
    let open = b"gl_FragColor = vec4(0.0, 0.0,";
    let at = open.len() - 9; // after `vec4(`
    assert!(!ac_keeps_alpha(open, at));
    let mut long_swizzle = b"FragmentColor.".to_vec();
    long_swizzle.extend(core::iter::repeat_n(b'a', 1 << 16));
    assert!(!ac_writes_alpha(&long_swizzle));
    assert!(ac_writes_alpha(b"FragmentColor . ar *= x;"));
    assert!(!ac_writes_alpha(b"FragmentColor.a == 1.0"));
    assert!(!ac_writes_alpha(b"gl_FragColor.xyz = v;"));
    assert!(!ac_writes_alpha(b"FragmentColor = vec4(1.0);"));
    assert!(!ac_writes_alpha(b"gl_FragColor = vec4(col, FragmentColor.a);"));
    assert!(ac_writes_alpha(b"gl_FragColor = vec4(FragmentColor.rgb, 0.5);"));
}

#[test]
fn every_capability_is_found_by_its_macro_and_its_globals() {
    assert_eq!((CX_CAPS[0].name, CX_DEF_ALLOY), ("CX_ALLOY", 1));
    assert_eq!((CX_CAPS[1].name, CX_DEF_SELFILLUM), ("CX_SELFILLUM", 2));
    assert_eq!(ac_used_cx_mask(b"cxSelfIllumX = cxSelf;", b"vec3 cxSelfIllum;"), 0);
    for (i, c) in CX_CAPS.iter().enumerate() {
        let (bit, name) = (1u32 << i, c.name);
        let all = CX_CAPS.iter().enumerate().filter(|r| r.1.name == name).fold(0, |m, r| m | 1u32 << r.0);
        assert_eq!(ac_defined_cx_mask(format!("float a;\n  # define {name} 1\n").as_bytes()), all, "{name}");
        assert_eq!(ac_defined_cx_mask(format!("#define {name}X 1\n#ifdef {name}\n#endif\n").as_bytes()), 0, "{name}");
        // a stage takes the capability's branch under an environment that has it, and its stock one under one that predates it
        let stage = format!("#ifdef {name}\nnew\n#else\nold\n#endif\n#if !defined({name})\nolder\n#endif\n");
        assert_eq!(ac_alloy_branch(&stage, all), "\nnew\n\n\n\n\n\n\n", "{name}");
        assert_eq!(ac_alloy_branch(&stage, !all), stage, "{name}: left to the GLSL compiler, which has no such macro");
        assert_eq!(c.globals.is_empty(), c.define.is_empty(), "{name}");
        assert!(c.seed.is_empty() || c.globals.iter().any(|g| c.seed.starts_with(g)), "{name}");
        for g in c.globals {
            let (names, has) = (format!("{g} = x;"), format!("float {g};"));
            assert_eq!(ac_used_cx_mask(names.as_bytes(), has.as_bytes()), bit, "{g}");
            assert_eq!(ac_used_cx_mask(names.as_bytes(), b"float other;"), 0, "{g}: the environment predates it");
            assert_eq!(ac_used_cx_mask(b"x = y;", has.as_bytes()), 0, "{g}: the stage never names it");
        }
    }
}

#[test]
fn alloy_branch_and_stage_branch_match_selfcheck_fixtures() {
    let nest = "a\n#ifndef CX_ALLOY\n#ifdef CX_ALLOY\nb\n#else\nc\n#endif\n#if X\nd\n#endif\n#else\ne\n#ifndef CX_ALLOY\nf\n#elif Y\ng\n#else\nh\n#endif\n#endif\ni";
    let kept = "a\n\n\n\n\n\n\n\n\n\n\ne\n\n\n#if Y\ng\n#else\nh\n#endif\n\ni";
    assert_eq!(ac_alloy_branch(nest, CX_DEF_ALLOY | CX_DEF_SELFILLUM), kept);
    assert_eq!(ac_defined_cx_mask(b"#define CX_ALLOY 1\n#define CX_AO 1\n"), CX_DEF_ALLOY | CX_DEF_AO);
    assert_eq!(
        ac_alloy_branch("#ifdef CX_AO\ncxAo = 0.5;\n#else\ncxAo = 1.0;\n#endif\n", CX_DEF_ALLOY | CX_DEF_AO),
        "\ncxAo = 0.5;\n\n\n\n"
    );
    assert_eq!(
        ac_alloy_branch("#ifdef CX_AO\ncxAo = 0.5;\n#endif\n", CX_DEF_ALLOY),
        "#ifdef CX_AO\ncxAo = 0.5;\n#endif\n"
    );
    assert_eq!(
        ac_alloy_branch("#if defined(CX_ALLOY) && FOO\nx\n#endif\n", CX_DEF_ALLOY),
        "#if defined(CX_ALLOY) && FOO\nx\n#endif\n"
    );
    assert_eq!(
        ac_alloy_branch("#ifdef CX_ALLOY\nx\n", CX_DEF_ALLOY),
        "#ifdef CX_ALLOY\nx\n"
    );
    // Bug fix verification: `#elif defined(CX_ALLOY)` after `#ifndef CX_ALLOY` settles cleanly.
    assert_eq!(
        ac_alloy_branch("#ifndef CX_ALLOY\nold\n#elif defined(CX_ALLOY)\nnew\n#endif", CX_DEF_ALLOY),
        "\n\n\nnew\n"
    );
    // StageBranch dual-stage include.
    let dual = "#if SHADER_TYPE == 1\nvs_code\n#else\nfs_code\n#endif";
    assert_eq!(ac_stage_branch(dual, false), "\nvs_code\n\n\n");
    assert_eq!(ac_stage_branch(dual, true), "\n\n\nfs_code\n");
}

#[test]
fn stock_shaped_matches_stock_vs_and_fs() {
    let stock_vs = "// header\n#define SHADER_TYPE 1\n#define NORMAL_MAP 1\n#include \"inc_standard\"\nvoid main ()\n{\n    ApplyStandardShader();\n}\n";
    let stock_fs = "#define SHADER_TYPE 2\n#define NORMAL_MAP 1\n#include \"inc_standard\"\nvoid main ()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n";
    assert!(ac_stock_shaped(stock_vs, false));
    assert!(ac_stock_shaped(stock_fs, true));
    assert!(!ac_stock_shaped(
        &stock_fs.replace("inc_standard", "my_inc"),
        true
    ));
    assert!(!ac_stock_shaped(
        &stock_fs.replace("ApplyStandardShader();", "ApplyStandardShader();\n    FragmentColor.r = 1.0;"),
        true
    ));
}

#[test]
fn unshadow_matches_approved_examples_e5_to_e13() {
    // E5 local
    let e5 = "void main()\n{\n    vec4 FragmentColor = vec4(0.25, 0.5, 0.75, 1.0);\n    gl_FragColor = FragmentColor;\n}\n";
    let r5 = ac_to_working_colour(e5, None);
    assert!(r5.contains("vec4 cxOwnFragmentColor = vec4(0.25, 0.5, 0.75, 1.0);"));
    assert!(r5.contains("FragmentColor = cxOwnFragmentColor;"));

    // E6 param
    let e6 = "void Hand(vec4 FragmentColor)\n{\n    gl_FragColor = FragmentColor;\n}\n";
    let r6 = ac_to_working_colour(e6, None);
    assert!(r6.contains("void Hand(vec4 cxOwnFragmentColor)"));
    assert!(r6.contains("FragmentColor = cxOwnFragmentColor;"));

    // E8 unbalanced braces
    let e8 = "void main()\n{\n    vec4 FragmentColor = vec4(1.0);\n}\n}\n";
    assert_eq!(ac_unshadow(e8), e8);
    let written = "void main()\n{\n    vec4 FragmentColor = vec4(1.0);\n    gl_FragColor = FragmentColor;\n}\n}\n";
    assert_eq!(ac_unshadow(written), written);

    // E9 struct member untouched
    let e9 = "struct Layer { vec4 FragmentColor; float w; };\nvoid main() { Layer l; gl_FragColor = l.FragmentColor; }\n";
    let r9 = ac_to_working_colour(e9, None);
    assert!(r9.contains("struct Layer { vec4 FragmentColor; float w; };"));
    assert!(r9.contains("FragmentColor = l.FragmentColor;"));

    // E10 multi-declarator
    let e10 = "void main()\n{\n    vec4 tint = vec4(1.0), FragmentColor = vec4(0.25);\n    gl_FragColor = FragmentColor * tint;\n}\n";
    let r10 = ac_to_working_colour(e10, None);
    assert!(r10.contains("vec4 tint = vec4(1.0), cxOwnFragmentColor = vec4(0.25);"));
    assert!(r10.contains("FragmentColor = cxOwnFragmentColor * tint;"));

    // E11 initializer reads global
    let e11 = "void main()\n{\n    vec4 FragmentColor = FragmentColor * vec4(1.1);\n    gl_FragColor = FragmentColor;\n}\n";
    let r11 = ac_to_working_colour(e11, None);
    assert!(r11.contains("vec4 cxOwnFragmentColor = FragmentColor * vec4(1.1);"));
    assert!(r11.contains("FragmentColor = cxOwnFragmentColor;"));

    // E12 call argument untouched
    let e12 = "void main()\n{\n    vec4 c = mix(vec4(0.0), FragmentColor, 0.5);\n    gl_FragColor = c;\n}\n";
    let r12 = ac_to_working_colour(e12, None);
    assert!(!r12.contains(SHADOW_NAME));

    // E13 struct member read into local FragmentColor
    let e13 = "struct Layer { vec4 FragmentColor; };\nvoid main()\n{\n    Layer l;\n    vec4 FragmentColor = l.FragmentColor;\n    gl_FragColor = FragmentColor;\n}\n";
    let r13 = ac_to_working_colour(e13, None);
    assert!(r13.contains("vec4 cxOwnFragmentColor = l.FragmentColor;"));
    assert!(r13.contains("FragmentColor = cxOwnFragmentColor;"));
}

#[test]
fn split_main_handles_post_hoist_alpha_unlit_and_deep_call_chain() {
    // Post hoist
    let post_src = "void CxContentMain()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    float glow = 0.5, other = 1.0;\n    FragmentColor.rgb *= other;\n    ApplyStandardShader();\n    FragmentColor.rgb += vec3(glow);\n    FragmentColor = FragmentColor;\n}\n";
    let r = ac_split_main(post_src, true, false);
    assert!(r.refused.is_none());
    assert!(r.post && !r.alpha_post && !r.unlit_post);
    assert!(r.text.contains("float cxHoist_glow;"));
    assert!(r.text.contains("cxHoist_glow = 0.5;"));
    assert!(r.text.contains("float other = 1.0;"));
    assert!(r.text.contains("FragmentColor.rgb += vec3(cxHoist_glow);"));

    // Alpha-only post
    let alpha_src = "void CxContentMain()\n{\n    ApplyStandardShader();\n    FragmentColor = vec4(FragmentColor.rgb, 0.5);\n}\n";
    let ra = ac_split_main(alpha_src, false, false);
    assert!(ra.post && ra.alpha_post && ra.sets_alpha && !ra.unlit_post);

    // Unlit inout helper overwrite
    let unlit_src = "void mainImage(inout vec4 fragColor)\n{\n    fragColor = vec4(vec3(0.5), 1.0);\n}\nvoid CxContentMain()\n{\n    ApplyStandardShader();\n    mainImage(FragmentColor);\n    FragmentColor = FragmentColor;\n}\n";
    let ru = ac_split_main(unlit_src, false, false);
    assert!(ru.post && !ru.alpha_post && ru.unlit_post && ru.sets_alpha && !ru.cuts);

    // Unlit with non-1.0 alpha marks cuts
    let cut_src = "void Paint(out vec4 fragColor) { fragColor = vec4(1.0, 0.2, 0.8, fFade); }\nvoid CxContentMain()\n{\n    ApplyStandardShader();\n    Paint(FragmentColor);\n}\n";
    let rc = ac_split_main(cut_src, false, false);
    assert!(rc.post && rc.unlit_post && rc.sets_alpha && rc.cuts);

    // 200-deep call chain iterative worklist
    let mut chain_read = String::from("float c200() { return FragmentColor.r; }\n");
    let mut chain_own = String::from("float c200() { return 0.5; }\n");
    for i in (0..200).rev() {
        let line = alloc::format!("float c{}() {{ return c{}(); }}\n", i, i + 1);
        chain_read.push_str(&line);
        chain_own.push_str(&line);
    }
    let main_tail = "void CxContentMain()\n{\n    ApplyStandardShader();\n    FragmentColor = vec4(c0());\n}\n";
    chain_read.push_str(main_tail);
    chain_own.push_str(main_tail);
    assert!(!ac_split_main(&chain_read, false, false).unlit_post);
    assert!(ac_split_main(&chain_own, false, false).unlit_post);

    // Whole stage without ApplyStandardShader
    let whole_src = "void CxContentMain()\n{\n    FragmentColor = vec4(1.0, 0.0, 0.0, 1.0);\n}\n";
    let rw = ac_split_main(whole_src, false, false);
    assert!(rw.post && !rw.cuts && !rw.sets_alpha);
    assert!(rw.text.contains("void CxContentMain()\n{\n}"));

    // Unclosed main refuses gracefully
    let bad = "void CxContentMain() { float x = 1.0;";
    assert!(ac_split_main(bad, false, false).refused.is_some());
}

/// A stage with its own copy of the stock lighting call, the shape SWLOR's Havoc shaders have; `tail` follows the
/// call in the copy, `end` closes `main`.
fn inline_stage(tail: &str, end: &str) -> String {
    alloc::format!(
        "#define LIGHTING 1\n#define KEYHOLING 1\nfloat Glow() {{ return 0.5; }}\nfloat Lum() {{ return FragmentColor.r; }}\n\
         void Own(vec3 e)\n{{\n#if LIGHTING == 1\n#if FRAGMENT_LIGHTING == 1 || FRAGMENT_NORMAL == 1\n\
         ComputeLighting(FragmentColor, vFragmentNormal);\n#else\n#if SELF_ILLUMINATION_MAP == 1\nif (texture5Bound != 0) {{ FragmentColor.rgb *= 2.0; }}\n\
         else\n#endif\n{{ FragmentColor *= VertexColor; }}\n#endif\n#endif\n{tail}\n}}\n\
         void CxContentMain()\n{{\nFragmentColor = vec4(0.5);\nOwn(vec3(0.1));\n{end}\n}}\n"
    )
}

const TO_DISPLAY: &str = "FragmentColor.rgb = RevertColorSpace(FragmentColor.rgb);";

#[test]
fn a_stage_that_only_adds_light_after_its_own_lighting_call_is_deferred() {
    let havoc = alloc::format!(
        "FragmentColor.rgb += ApplyColorSpace(e);\n#if KEYHOLING == 1\nApplyKeyhole(FragmentColor);\n#endif\n{TO_DISPLAY}\n\
         #if FOG == 1\nApplyFog(FragmentColor);\n#endif\n#if GAMMA_CORRECTION == 1\n#if COLOR_CORRECTION_TYPE == 1\n\
         FragmentColor = ColorClamp(FragmentColor);\n#elif COLOR_CORRECTION_TYPE == 2\nFragmentColor.rgb = ACESFilm(FragmentColor.rgb);\n\
         #endif\n#endif\nApplyDebugModeOutput(FragmentColor);"
    );
    for (tail, end) in [
        (havoc.as_str(), "FragmentColor = vec4(FragmentColor.rgb, 0.5);"),
        (havoc.as_str(), "FragmentColor = FragmentColor;"),
        (TO_DISPLAY, "FragmentColor.a = FragmentColor.a * Glow();"),
        ("float k = Glow();\nFragmentColor.rgb += e * k;", TO_DISPLAY),
    ] {
        let r = ac_split_main(&inline_stage(tail, end), false, false);
        assert!(r.refused.is_none() && r.post && r.alpha_post && r.self_illum && r.sets_alpha, "{tail} / {end}");
        assert!(r.text.contains("CxConLitBegin(CX_LIT_ADDS);\n    CxContentRun();"));
        assert!(r.text.contains("void CxContentPost()\n{\n    FragmentColor.a = cxConLit.a;\n}"));
    }
}

#[test]
fn a_stage_that_edits_the_lit_colour_after_its_own_lighting_call_runs_again() {
    let glow = alloc::format!("FragmentColor.rgb += e;\n{TO_DISPLAY}");
    let forward = |src: &str, why: &str| {
        let r = ac_split_main(src, false, false);
        assert!(r.refused.is_none() && r.post && !r.alpha_post && !r.self_illum, "{why}");
        assert!(r.text.contains("CxConLitReplay();\n    CxContentRun();"), "{why}");
    };
    for (tail, why) in [
        ("FragmentColor.rgb *= 0.5;", "scales the lit colour"),
        ("FragmentColor.rgb += e * FragmentColor.g;", "adds a share of the lit colour"),
        ("FragmentColor.rgb += e * Lum();", "reads the lit colour through a function"),
        ("vec3 c = FragmentColor.rgb;", "copies the lit colour"),
        ("if (Glow() > 0.1) { FragmentColor.rgb += e; }", "a conditional edit is not read"),
        ("ApplyTargetGroundHighlighting(FragmentColor);", "a server's own inc_target may answer that"),
        ("#if UNKNOWN_MACRO == 1\nFragmentColor.rgb *= 0.5;\n#endif", "a branch that may be compiled"),
        ("#define FC FragmentColor\nFC.rgb *= 0.5;", "a macro hides the edit"),
        ("if (e.r > 0.5) return;", "leaves before it converts"),
        ("#if ((((((((((((((((((((((((((((((((((((((((1))))))))))))))))))))))))))))))))))))))))\nFragmentColor.rgb *= 0.5;\n#endif", "an expression nested past the cap"),
    ] {
        forward(&inline_stage(&alloc::format!("{tail}\n{glow}"), ""), why);
    }
    forward(&inline_stage(&glow, "FragmentColor.rgb += vec3(0.1);"), "adds in display space");
    forward(&inline_stage(&glow, TO_DISPLAY), "converts twice");
    forward(&inline_stage("FragmentColor.rgb += e;", ""), "never converts, so the sum is not linear");
    forward(&inline_stage(&glow, "FragmentColor = vec4(FragmentColor.rgb, 1.0) * vec4(2.0);"), "scales past the constructor");
    let sure = inline_stage(&glow, "");
    forward(&sure.replace("#if LIGHTING == 1", "#if UNKNOWN_MACRO == 1"), "the call may not be compiled");
    forward(&sure.replace("Own(vec3(0.1));", "if (Glow() > 0.1) Own(vec3(0.1));"), "the call may not be reached");
    forward(&sure.replace("Own(vec3(0.1));", "Own(vec3(0.1));\nOwn(vec3(0.1));"), "lit twice");
    forward(&alloc::format!("void ApplyFog(inout vec4 c) {{ c *= 0.5; }}\n{sure}"), "brings its own ApplyFog");

    // One that brings its own ComputeLighting, or names it only in a comment, still lights itself
    let own = alloc::format!("void ComputeLighting(inout vec4 c, vec3 n) {{ c *= 0.5; }}\n{sure}");
    assert!(!ac_split_main(&own, false, false).text.contains("CxContentRun"));
    let named = "void CxContentMain()\n{\n    // ComputeLighting(FragmentColor, n);\n    FragmentColor = vec4(1.0);\n}\n";
    assert!(!ac_split_main(named, false, false).text.contains("CxContentRun"));
}

#[test]
fn a_content_marker_is_read_with_its_end() {
    let m = ac_parse_splice_marker(b"// $VANILLA-CONTENT fs_a vs_b\nstub\n// $VANILLA-END\n", 0);
    assert_eq!((m.kind, m.has_end), (SPLICE_KIND_CONTENT, 1));
}

#[test]
fn splice_marker_fixes_same_line_end_and_crlf_bugs() {
    // Same-line END must not produce end_at < eol + 1 (C# threw ArgumentOutOfRangeException).
    let hostile = b"// $VANILLA foo // $VANILLA-END\nstub\n";
    let sp = ac_parse_splice_marker(hostile, 0);
    assert_eq!(sp.kind, SPLICE_KIND_BEGIN);
    assert_eq!(sp.has_end, 0);

    // CRLF line endings trim `\r` off resref/partner cleanly.
    let crlf = b"head\r\n// $VANILLA-CONTENT fs_a vs_b\r\nstub\r\n// $VANILLA-END\r\n";
    let sp2 = ac_parse_splice_marker(crlf, 0);
    assert_eq!(sp2.kind, SPLICE_KIND_CONTENT);
    assert_eq!(sp2.has_end, 1);
    assert_eq!(
        &crlf[sp2.resref_start as usize..(sp2.resref_start + sp2.resref_len) as usize],
        b"fs_a"
    );
    assert_eq!(
        &crlf[sp2.partner_start as usize..(sp2.partner_start + sp2.partner_len) as usize],
        b"vs_b"
    );
}

#[test]
fn world_impulses_nan_guards_coalesce_evict_and_expire() {
    let mut core = WorldImpulsesCore::new();
    // NaN/Inf inputs dropped cleanly.
    assert_eq!(
        core.blast(true, [0.0; 3], f32::NAN, f32::NAN, [0.0; 3], 1.0, 1.0, 0, 0)
            .action,
        IMP_BLAST_IGNORED
    );
    assert_eq!(
        core.blast(
            true,
            [f32::INFINITY, 0.0, 0.0],
            f32::NAN,
            6.0,
            [0.0; 3],
            1.0,
            1.0,
            0,
            0
        )
        .action,
        IMP_BLAST_IGNORED
    );
    // NaN glowScale and tint channel sanitized instead of poisoning ring!
    let b0 = core.blast(
        true,
        [0.0, 0.0, 0.0],
        f32::NAN,
        6.0,
        [1.0, f32::NAN, 0.2],
        f32::NAN,
        1.0,
        0x42,
        ac_imp_model_hash(b"VFX_ICE"),
    );
    assert_eq!(b0.action, IMP_BLAST_INSERTED);
    let blk = core.pack_block(true, 1.0, 1.0, 1.0, 1.0, false);
    assert_eq!(blk.counts[0], 1);
    assert!(blk.wave_tint[0][0].is_finite() && blk.wave_tint[0][1].is_finite());

    // Step(NaN) must not corrupt active wave into zombie.
    core.step(true, f32::NAN);
    assert_eq!(ac_imp_count_live(&core.live), 1);
    assert_eq!(core.elapsed[0], 0.0);

    // Monotonic expansion and previous-frame snapshot.
    let r0 = blk.wave_pos[0][3];
    core.step(true, 0.12);
    let blk1 = core.pack_block(true, 1.0, 1.0, 1.0, 1.0, false);
    assert_eq!(blk1.counts[2], 1);
    assert!((blk1.prev_wave_pos[0][3] - r0).abs() < 1e-4);
    assert!(blk1.wave_pos[0][3] > r0);

    // Source self-exclusion + NaN query guard.
    let near = [blk1.wave_pos[0][3], 0.0, 0.5];
    let v_self = core.sample_field(near, 9.5, 4.5, true, 0x42, 0);
    assert_eq!(v_self, [0.0, 0.0, 0.0]);
    let v_other = core.sample_field(near, 9.5, 4.5, true, 0x99, 0);
    assert!(v_other[0] > 0.5);
    assert_eq!(
        core.sample_field([f32::NAN, 0.0, 0.0], 9.5, 4.5, true, 0, 0),
        [0.0, 0.0, 0.0]
    );
    assert_eq!(core.gust_mask_at(true, 1.0, [f32::NAN, 0.0]), 1.0);
    assert!(core.gust_mask_at(true, 1.0, [blk1.wave_pos[0][3] * 0.5, 0.0]) < 0.25);

    // Ring eviction caps at IMP_MAX_SLOTS (8).
    for i in 0..12 {
        core.blast(
            true,
            [-60.0 + (i as f32) * 12.0, 0.0, 0.0],
            f32::NAN,
            5.0,
            [0.0; 3],
            0.25,
            1.0,
            0,
            0,
        );
    }
    assert_eq!(ac_imp_count_live(&core.live), IMP_MAX_SLOTS as u32);

    // Expiry after 10 seconds clears all waves cleanly.
    for _ in 0..40 {
        core.step(true, 0.25);
    }
    assert_eq!(ac_imp_count_live(&core.live), 0);
}

#[test]
fn renderer_contract_and_pass_order_validation() {
    // RecordSafe ignores comments and non-matching types like dmat4/ivec4.
    let ok_rec = b"struct CxDraw { /* mat4 fake; */ mat4 model; vec4 rot; ivec4 extra; };";
    assert!(ac_record_safe(ok_rec, b"CxDraw", 20));
    assert!(!ac_record_safe(ok_rec, b"CxDraw", 72));
    assert!(ac_record_safe(b"void main() {}", b"CxDraw", 72));

    // Std140 members strips block comments cleanly.
    let blk = "layout(std140, binding = 0) uniform CxPass {\n /* comment */ vec4 uLocalLight[64];\n};";
    assert_eq!(
        ac_std140_members(blk, "CxPass").as_deref(),
        Some("layout(std140,binding=0)uniformCxPass{vec4uLocalLight[64];")
    );

    // SlotSafe via vk_glsl_core::glsl_scan_opaques.
    assert!(ac_slot_safe(
        b"uniform sampler2D uA, uSrc;\nvoid main() {}",
        &[b"uSrc"]
    ));
    assert!(!ac_slot_safe(
        b"/* uniform sampler2D uSrc; */\nvoid main() {}",
        &[b"uSrc"]
    ));
    assert!(!ac_slot_safe(
        b"layout(binding = 0, rgba8) uniform image2D uSrc;\nvoid main() {}",
        &[b"uSrc"]
    ));

    // Canonical 49-pass order passes validation.
    let mut ids = Vec::with_capacity(PASS_COUNT);
    let mut revs = Vec::with_capacity(PASS_COUNT);
    for i in 0..PASS_COUNT {
        ids.push(i as u8);
        revs.push(PASS_REVOKE_EXPLICIT);
    }
    assert_eq!(ac_validate_pass_order(&ids, &revs, 1).code, PASS_ORDER_OK);
    // Swapping particles ahead of emitsim fails dependency check.
    ids.swap(PASS_EMITSIM as usize, PASS_PARTICLES as usize);
    assert_eq!(
        ac_validate_pass_order(&ids, &revs, 1).code,
        PASS_ORDER_BAD_DEPENDENCY
    );
    // Missing revoke fails.
    let bad_rev = vec![PASS_REVOKE_NONE; 1];
    assert_eq!(
        ac_validate_pass_order(&[PASS_OWNEDTEX], &bad_rev, 1).code,
        PASS_ORDER_MISSING_REVOKE
    );
    // Zero area epoch fails.
    assert_eq!(
        ac_validate_pass_order(&[PASS_OWNEDTEX], &[PASS_REVOKE_NO_REVOKE], 0).code,
        PASS_ORDER_AREA_EPOCH_ZERO
    );
}

#[test]
fn compound_if_with_inline_comment_and_multidecl_hoist_preserve_semantics() {
    // Compound #if with inline /* comment */ must NOT truncate trailing `&& defined(FOO)`.
    let compound = "#if defined(CX_ALLOY) /* alloy */ && defined(FOO)\nfloat x = 1.0;\n#endif\n";
    assert_eq!(ac_alloy_branch(compound, CX_DEF_ALLOY), compound);

    let compound_stage = "#if SHADER_TYPE == 1 /* vs */ && defined(BAR)\nfloat x = 1.0;\n#endif\n";
    assert_eq!(ac_stage_branch(compound_stage, false), compound_stage);

    // Unbalanced parens in SHADER_TYPE must NOT be treated as valid stage guard.
    let unbalanced = "#if (SHADER_TYPE == 1\nfloat x = 1.0;\n#endif\n";
    assert_eq!(ac_stage_branch(unbalanced, false), unbalanced);

    // Directives inside /* ... */ block comments must NOT corrupt the #if stack.
    let commented = "/*\n#ifdef CX_ALLOY\n*/\n#ifdef CX_ALLOY\nfloat ok = 1.0;\n#endif\n";
    let settled = ac_alloy_branch(commented, CX_DEF_ALLOY);
    assert!(settled.contains("float ok = 1.0;"));
    assert!(settled.contains("/*"));
    assert!(settled.contains("*/"));

    // Unshadow multi-declarator preceded by #ifdef line still detects declaration.
    let unsh = "void f() {\n#ifdef FOO\nvec4 a = vec4(0.0), FragmentColor = vec4(1.0);\n#endif\n}\n";
    let out_unsh = ac_unshadow(unsh);
    assert!(out_unsh.contains(SHADOW_NAME));

    // SplitMain must NOT silently drop unparseable multi-dim array declarator `b[2][2]`.
    let multi = "void CxContentMain() {\n    float a = 1.0, b[2][2];\n    ApplyStandardShader();\n    FragmentColor.rgb += vec3(a);\n}\n";
    let sp = ac_split_main(multi, false, false);
    assert!(sp.text.contains("b[2][2]"), "unparseable declarator was silently dropped: {}", sp.text);
}

#[test]
fn world_impulses_coalescing_eviction_combat_and_frame_edges() {
    let mut imp = WorldImpulsesCore::new();
    // Wave coalescing within window & radius, plus expansion when larger.
    let r1 = imp.blast(true, [0.0, 0.0, 0.0], 2.0, 5.0, [1.0, 1.0, 1.0], 0.5, 1.0, 10, 100);
    assert_eq!(r1.action, IMP_BLAST_INSERTED);
    let r2 = imp.blast(true, [0.2, 0.0, 0.0], 1.5, 4.0, [1.0, 1.0, 1.0], 0.5, 1.0, 11, 101);
    assert_eq!(r2.action, IMP_BLAST_COALESCED);
    let r3 = imp.blast(true, [0.1, 0.0, 0.0], 2.5, 9.0, [1.0, 1.0, 1.0], 0.5, 1.0, 12, 102);
    assert_eq!(r3.action, IMP_BLAST_COALESCED_EXPANDED);

    // NaN / Inf / <=0 dt must be a no-op (never poison active elapsed timers).
    imp.step(true, f32::NAN);
    imp.step(true, f32::INFINITY);
    imp.step(true, 0.0);
    imp.step(true, -0.5);
    assert_eq!(ac_imp_count_live(&imp.live), 1);

    // Fill remaining wave slots with staggered ages and confirm oldest slot is evicted.
    for k in 1..IMP_MAX_SLOTS {
        imp.step(true, 0.05);
        let res = imp.blast(true, [(k as f32) * 10.0, 0.0, 0.0], 1.0, 5.0, [1.0; 3], 0.5, 1.0, k as u32, k as u32);
        assert_eq!(res.action, IMP_BLAST_INSERTED);
    }
    assert_eq!(ac_imp_count_live(&imp.live), IMP_MAX_SLOTS as u32);
    let ev = imp.blast(true, [200.0, 0.0, 0.0], 1.0, 5.0, [1.0; 3], 0.5, 1.0, 99, 999);
    assert_eq!(ev.action, IMP_BLAST_INSERTED);
    assert_eq!(ev.slot, 0); // slot 0 was the oldest!

    // Combat hit below vs above heavy threshold + weapon swing NaN/zero direction guards.
    let light = imp.combat_hit(true, true, [0.0; 3], [1.0, 0.0], 0.3, 4.0);
    assert_eq!(light.emit_wave, 0);
    let heavy = imp.combat_hit(true, true, [0.0; 3], [0.0, 0.0], 0.9, 4.0);
    assert_eq!(heavy.emit_wave, 1);
    assert!(imp.weapon_swing(true, true, [0.0; 3], [1.0, 0.0], 2.0, 4.0));
    assert!(!imp.weapon_swing(true, true, [f32::NAN, 0.0, 0.0], [1.0, 0.0], 2.0, 4.0));

    // Frame step duplicate skip + scene change clears all active waves/wakes.
    assert_eq!(ac_imp_frame_action(1, 99, 1, 100), IMP_FRAME_STEP);
    assert_eq!(ac_imp_frame_action(1, 100, 1, 100), IMP_FRAME_SKIP);
    assert_eq!(ac_imp_frame_action(1, 100, 2, 100), IMP_FRAME_CLEAR_AND_STEP);
    imp.clear_active();
    assert_eq!(ac_imp_count_live(&imp.live), 0);
    assert_eq!(ac_imp_count_live(&imp.wake_live), 0);
}

#[test]
fn world_impulses_pack_block_marks_only_walker_wakes_across_slot_gaps() {
    let mut imp = WorldImpulsesCore::new();

    // Slot 0: short-lived combat wake (will expire to create a slot gap).
    assert!(imp.add_wake(
        true,
        [0.0, 0.0, 0.0],
        [0.5, 0.0, 0.0],
        0.85,
        0.25,
        [0.0; 3],
        0.35,
        0.5,
        WAKE_KIND_COMBAT,
        4.0,
    ));
    // Slot 1: walker wake.
    assert!(imp.add_wake(
        true,
        [10.0, 0.0, 0.0],
        [10.8, 0.0, 0.0],
        0.90,
        1.85,
        [0.0; 3],
        0.35,
        0.65,
        WAKE_KIND_WALKER,
        4.0,
    ));
    // Slot 2: projectile wake.
    assert!(imp.add_wake(
        true,
        [20.0, 0.0, 0.0],
        [21.5, 0.0, 0.0],
        1.35,
        1.15,
        [1.0, 0.4, 0.1],
        0.75,
        1.0,
        WAKE_KIND_PROJECTILE,
        6.0,
    ));
    // Slot 3: second walker wake.
    assert!(imp.add_wake(
        true,
        [30.0, 0.0, 0.0],
        [30.9, 0.0, 0.0],
        0.90,
        1.85,
        [0.0; 3],
        0.35,
        0.65,
        WAKE_KIND_WALKER,
        4.0,
    ));

    // Expire slot 0 so packed indices shift: packed 0 = slot 1 (walker), 1 = slot 2 (proj), 2 = slot 3 (walker).
    imp.step(true, 0.30);

    let blk_air_off = imp.pack_block(true, 1.0, 1.0, 1.0, 1.0, false);
    assert_eq!(blk_air_off.counts[1], 3);
    assert_eq!(blk_air_off.counts[3] & IMP_FLAG_AIR_WAVES, 0);
    assert_eq!(
        (blk_air_off.counts[3] >> IMP_FLAG_WALKER_WAKE_SHIFT) & 0xFF,
        0b0000_0101
    );

    let blk_air_on = imp.pack_block(true, 1.0, 1.0, 1.0, 1.0, true);
    assert_eq!(blk_air_on.counts[1], 3);
    assert_eq!(blk_air_on.counts[3] & IMP_FLAG_AIR_WAVES, IMP_FLAG_AIR_WAVES);
    assert_eq!(
        (blk_air_on.counts[3] >> IMP_FLAG_WALKER_WAKE_SHIFT) & 0xFF,
        0b0000_0101
    );
}

#[test]
fn dead_ifdef_frag_depth_is_ignored_while_live_branches_stay_conservative() {
    let dead_src = "\
void CxContentMain() {
    FragmentColor = vec4(1.0);
    SetupStandardShaderInputs();
    ApplyStandardShader();
    if (FragmentColor.a <= 0.001) discard;
    FragmentColor.a = 1.0;
#ifdef WM_TYPE0_DEPTH_SNAPSHOT
    float d = texelFetch(texFBDepth, ivec2(gl_FragCoord.xy), 0).r;
    if (gl_FragCoord.z > d) discard;
    gl_FragDepth = d;
#endif
    FragmentColor = FragmentColor;
}
";
    let dead_facts = ac_stage_facts(dead_src.as_bytes(), dead_src.as_bytes(), true, false);
    assert_eq!(dead_facts.writes_depth, 0);
    let dead_split = ac_split_main(dead_src, false, false);
    assert!(dead_split.post && dead_split.alpha_post && dead_split.sets_alpha);

    let dead_if_def = "\
void main() {
#if defined(WM_TYPE0_DEPTH_SNAPSHOT)
    gl_FragDepth = 0.5;
#endif
}
";
    assert_eq!(ac_stage_facts(dead_if_def.as_bytes(), dead_if_def.as_bytes(), true, false).writes_depth, 0);

    let defined_src = format!("#define WM_TYPE0_DEPTH_SNAPSHOT 1\n{}", dead_src);
    let live_facts = ac_stage_facts(defined_src.as_bytes(), defined_src.as_bytes(), true, false);
    assert_eq!(live_facts.writes_depth, 1);
    let live_split = ac_split_main(&defined_src, false, true);
    assert!(live_split.post && !live_split.alpha_post);

    let else_src = "\
void main() {
#ifdef UNDEFINED_FLAG
    float x = 1.0;
#else
    gl_FragDepth = 0.5;
#endif
}
";
    assert_eq!(ac_stage_facts(else_src.as_bytes(), else_src.as_bytes(), true, false).writes_depth, 1);

    let host_macro_src = "\
void main() {
#ifdef CX_ALLOY
    gl_FragDepth = 0.5;
#endif
}
";
    assert_eq!(ac_stage_facts(host_macro_src.as_bytes(), host_macro_src.as_bytes(), true, false).writes_depth, 1);

    let unbalanced_src = "\
void main() {
#ifdef UNDEFINED_FLAG
    gl_FragDepth = 0.5;
}
";
    assert_eq!(ac_stage_facts(unbalanced_src.as_bytes(), unbalanced_src.as_bytes(), true, false).writes_depth, 1);
}

#[test]
fn content_pair_verdict_cover_wanted_requests_forward_even_without_alpha_alter() {
    let base = ContentPairFlags {
        exists: 1,
        facts_read: 1,
        fwd: CONTENT_VK_READY,
        def: CONTENT_VK_READY,
        ..ContentPairFlags::default()
    };
    let plain_def = ac_content_pair_verdict(base);
    assert_eq!(plain_def.has_deferred, 1);
    assert_eq!(plain_def.is_forward_wanted, 0);

    let blended_no_alpha = ac_content_pair_verdict(ContentPairFlags {
        blend_wanted: 1,
        ..base
    });
    assert_eq!(blended_no_alpha.is_forward_wanted, 0);

    let cover_no_alpha = ac_content_pair_verdict(ContentPairFlags {
        cover_wanted: 1,
        moves: 1,
        ..base
    });
    assert_eq!(cover_no_alpha.has_deferred, 1);
    assert_eq!(cover_no_alpha.may_alter_alpha, 0);
    assert_eq!(cover_no_alpha.is_forward_wanted, 1);

    let missing = ac_content_pair_verdict(ContentPairFlags {
        exists: 0,
        cover_wanted: 1,
        ..base
    });
    assert_eq!(missing.is_forward_wanted, 0);
    assert_eq!(missing.is_plain, 1);
}

#[test]
fn a_local_declaration_is_read_only_whole() {
    let run = ["a b=".repeat(1 << 16).as_str(), "}"].concat();
    assert!(parse_local_decl(&run).is_none());
    let whole = parse_local_decl(&"xx float glow = 0.5, other = 1.0;"[3..]);
    assert_eq!(whole, Some(("", "float", "glow = 0.5, other = 1.0", 30)));
}

#[test]
fn an_unclosed_block_comment_runs_to_the_end() {
    assert_eq!(ac_strip_comments_to_space(&"/* ".repeat(1 << 17)), " ");
    assert_eq!(ac_strip_comments_to_space("a /* b */ c // d\ne /* f"), "a   c  \ne  ");
}

#[test]
fn content_pair_verdict_lets_only_a_surface_body_write_the_decal_layer() {
    let road = ContentPairFlags {
        exists: 1,
        facts_read: 1,
        vs_stock: 1,
        cuts: 1,
        sets_alpha: 1,
        surface_only: 1,
        fwd: CONTENT_VK_READY,
        def: CONTENT_VK_READY,
        ..ContentPairFlags::default()
    };
    let v = ac_content_pair_verdict(road);
    assert_eq!((v.writes_decal, v.may_alter_alpha), (1, 1));
    let refused = [
        ("missing", ContentPairFlags { exists: 0, ..road }),
        ("unsettled", ContentPairFlags { fwd: 0, def: 0, ..road }),
        ("forward only", ContentPairFlags { def: 0, ..road }),
        ("edits the lit colour or adds light", ContentPairFlags { surface_only: 0, ..road }),
        ("vertex half not known stock", ContentPairFlags { vs_stock: 0, ..road }),
        ("moves", ContentPairFlags { moves: 1, ..road }),
        ("writes its own depth", ContentPairFlags { writes_depth: 1, ..road }),
    ];
    for (why, f) in refused {
        assert_eq!(ac_content_pair_verdict(f).writes_decal, 0, "{why}");
    }
}
