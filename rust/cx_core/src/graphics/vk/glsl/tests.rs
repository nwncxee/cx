extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::ToString;

use super::*;

#[test]
fn bounds_overflow_and_words() {
    assert!(bounds_inside(96, 4, 100));
    assert!(!bounds_inside(97, 4, 100));
    assert!(bounds_inside(100, 0, 100));
    assert!(!bounds_inside(101, 0, 100));
    assert!(!bounds_inside(u64::MAX - 3, 8, 100));

    assert!(!bounds_inside_i64(i64::MAX - 3, 8, 100));
    assert!(!bounds_inside_i64(-4, 4, 100));
    assert!(!bounds_inside_i64(0, -1, 100));

    assert!(bounds_in_words(8, 16, 100));
    assert!(!bounds_in_words(2, 4, 100));
    assert!(!bounds_in_words(4, 6, 100));
    assert!(bounds_in_words_i64(8, 16, 100));
    assert!(!bounds_in_words_i64(-4, 4, 100));
}

#[test]
fn loose_block_math_and_std140() {
    assert_eq!(loose_align_up(0, 16), Some(0));
    assert_eq!(loose_align_up(1, 16), Some(16));
    assert_eq!(loose_align_up(16, 16), Some(16));
    assert_eq!(loose_align_up(17, 16), Some(32));
    assert_eq!(loose_align_up(5, 0), None);
    assert_eq!(loose_align_up(usize::MAX, 16), None);

    assert_eq!(loose_ring_capacity(0, 5), Some(16));
    assert_eq!(loose_ring_capacity(16, 16), Some(16));
    assert_eq!(loose_ring_capacity(16, 17), Some(32));
    assert_eq!(loose_ring_capacity(16, 100), Some(128));
    assert_eq!(loose_ring_capacity(16, usize::MAX), None);

    assert_eq!(loose_block_align_bytes(0), 0);
    assert_eq!(loose_block_align_bytes(4), 16);
    assert_eq!(loose_block_align_bytes(-1), -1);
    assert_eq!(loose_array_stride(32, 2), 16);
    assert_eq!(loose_array_stride(4, 1), 0);

    assert!(loose_is_int_kind(b"int"));
    assert!(loose_is_int_kind(b"uint"));
    assert!(loose_is_int_kind(b"bool"));
    assert!(loose_is_int_kind(b"ivec3"));
    assert!(loose_is_int_kind(b"uvec2"));
    assert!(loose_is_int_kind(b"bvec4"));
    assert!(!loose_is_int_kind(b"float"));
    assert!(!loose_is_int_kind(b"vec4"));

    // Verify LayoutFs hand-computed std140 offsets: float a(0), vec3 b(16), mat4 m(32, 64B),
    // vec4 arr[3](96, 48B), float c(144), vec2 d(152), total 160B.
    let mut cur = 0usize;
    let (a_al, a_sz, _) = loose_std140_type_layout(b"float", 1).unwrap();
    let (a_off, n1) = loose_std140_pack_member(cur, a_al as usize, a_sz as usize).unwrap();
    assert_eq!((a_off, a_sz), (0, 4));
    cur = n1;
    let (b_al, b_sz, _) = loose_std140_type_layout(b"vec3", 1).unwrap();
    let (b_off, n2) = loose_std140_pack_member(cur, b_al as usize, b_sz as usize).unwrap();
    assert_eq!((b_off, b_sz), (16, 12));
    cur = n2;
    let (m_al, m_sz, _) = loose_std140_type_layout(b"mat4", 1).unwrap();
    let (m_off, n3) = loose_std140_pack_member(cur, m_al as usize, m_sz as usize).unwrap();
    assert_eq!((m_off, m_sz), (32, 64));
    cur = n3;
    let (ar_al, ar_sz, ar_st) = loose_std140_type_layout(b"vec4", 3).unwrap();
    let (ar_off, n4) = loose_std140_pack_member(cur, ar_al as usize, ar_sz as usize).unwrap();
    assert_eq!((ar_off, ar_sz, ar_st), (96, 48, 16));
    cur = n4;
    let (c_al, c_sz, _) = loose_std140_type_layout(b"float", 1).unwrap();
    let (c_off, n5) = loose_std140_pack_member(cur, c_al as usize, c_sz as usize).unwrap();
    assert_eq!((c_off, c_sz), (144, 4));
    cur = n5;
    let (d_al, d_sz, _) = loose_std140_type_layout(b"vec2", 1).unwrap();
    let (d_off, n6) = loose_std140_pack_member(cur, d_al as usize, d_sz as usize).unwrap();
    assert_eq!((d_off, d_sz), (152, 8));
    assert_eq!(loose_align_up(n6, 16), Some(160));
}

#[test]
fn glsl_lexer_and_opaques_fixture() {
    let fs = "#version 460 core\n\
        flat in int vDraw;\n\
        in vec2 vUV;\n\
        uniform float uAlphaCut;\n\
        uniform sampler2D uTex;\n\
        uniform  sampler2D  uNrmTex, uSpecTex;\n\
        layout(set = 0, binding = 26) uniform usampler2D uLightRec;\n\
        layout(binding = 5) uniform readonly image2D uImg[4];\n\
        /* uniform sampler2D uGone; */\n\
        // layout(binding = 9) uniform image2D uGoneToo;\n";
    let ops = glsl_scan_opaques(fs.as_bytes());
    assert_eq!(ops.len(), 5);
    assert_eq!(&fs[ops[0].type_start as usize..(ops[0].type_start + ops[0].type_len) as usize], "sampler2D");
    assert_eq!(&fs[ops[0].name_start as usize..(ops[0].name_start + ops[0].name_len) as usize], "uTex");
    assert_eq!(ops[0].has_binding, 0);
    assert_eq!(ops[0].bind_kind, BIND_SAMPLED);

    assert_eq!(&fs[ops[1].name_start as usize..(ops[1].name_start + ops[1].name_len) as usize], "uNrmTex");
    assert_eq!(&fs[ops[2].name_start as usize..(ops[2].name_start + ops[2].name_len) as usize], "uSpecTex");

    assert_eq!(&fs[ops[3].type_start as usize..(ops[3].type_start + ops[3].type_len) as usize], "usampler2D");
    assert_eq!(&fs[ops[3].name_start as usize..(ops[3].name_start + ops[3].name_len) as usize], "uLightRec");
    assert_eq!(ops[3].has_binding, 1);
    assert_eq!(ops[3].binding, 26);
    assert_eq!(ops[3].has_set, 1);
    assert_eq!(ops[3].set, 0);

    assert_eq!(&fs[ops[4].type_start as usize..(ops[4].type_start + ops[4].type_len) as usize], "image2D");
    assert_eq!(&fs[ops[4].name_start as usize..(ops[4].name_start + ops[4].name_len) as usize], "uImg");
    assert_eq!(ops[4].has_binding, 1);
    assert_eq!(ops[4].binding, 5);
    assert_eq!(ops[4].bind_kind, BIND_STORAGE_IMAGE);
    assert_eq!(ops[4].array_len, 4);

    assert_eq!(glsl_skip_ws_and_comments(b"  /* hi */ // line\n  foo", 0), 21);
    assert_eq!(glsl_lex_ident(b"  foo_12 bar", 2), 8);
    assert_eq!(glsl_lex_uint(b"  42u", 2), Some((42, 4)));
}

#[test]
fn glsl_translate_matches_selfcheck_fixtures() {
    let mut units = BTreeMap::new();
    units.insert("uTex".to_string(), 0);
    units.insert("uNrmTex".to_string(), 3);
    units.insert("uSpecTex".to_string(), 4);

    let loose_vs = "#version 460 core\n\
        layout(location = 0) in vec3 aPos;\n\
        uniform mat4 uVP;\n\
        uniform int uDrawBase;\n\
        uniform vec4 uPlanes[6], uTint;   // a comma list with an array\n\
        out vec2 vUV;\n\
        flat out int vDraw;\n\
        void main() { vDraw = gl_DrawID + uDrawBase; vUV = uPlanes[0].xy + uTint.xy; gl_Position = uVP * vec4(aPos, 1.0); }\n";
    let loose_fs = "#version 460 core\n\
        flat in int vDraw;\n\
        in vec2 vUV;\n\
        uniform float uAlphaCut;\n\
        uniform vec4 uTint;\n\
        uniform float uGain = 2.0;\n\
        uniform sampler2D uTex;\n\
        uniform sampler2D uNrmTex, uSpecTex;\n\
        layout(binding = 26) uniform usampler2D uLightRec;\n\
        out vec4 frag;\n\
        void main() { frag = texture(uTex, vUV) * uTint * uGain + texture(uNrmTex, vUV) + texture(uSpecTex, vUV); if (frag.a < uAlphaCut) discard; }\n";

    let r = glsl_translate_graphics(loose_vs, loose_fs, &units, true, &[], 0, false, false);
    assert_eq!(r.error, None);
    let blk = "layout(std140, binding = 4) uniform CxLoose {\n    mat4 uVP;\n    vec4 uPlanes[6];\n    vec4 uTint;\n    float uGain;\n};";
    let push_blk = "layout(push_constant) uniform CxBatch { int uDrawBase; float uAlphaCut; int uSsaoOn; float uAoDirect; int uDecal; int uSolid; int uOitGob; float uPull; };";
    assert!(r.vs.contains(blk) && r.fs.contains(blk));
    assert!(r.vs.contains(push_blk) && r.fs.contains(push_blk));
    assert!(!r.vs.contains("\nuniform ") && !r.fs.contains("\nuniform "));
    assert_eq!(r.loose.len(), 4);
    assert_eq!(r.loose[1].array, "[6]");
    assert!(r.initializers.iter().any(|s| s == "uGain = 2.0"));
    assert!(r.vs.contains("layout(location = 0) out vec2 vUV;"));
    assert!(r.vs.contains("layout(location = 1) flat out int vDraw;"));
    assert!(r.fs.contains("layout(location = 1) flat in int vDraw;"));
    assert!(r.fs.contains("layout(location = 0) in vec2 vUV;"));
    assert!(r.fs.contains("layout(location = 0) out vec4 frag;"));
    assert!(r.fs.contains("layout(binding = 0) uniform sampler2D uTex;"));
    assert!(r.fs.contains("layout(binding = 3) uniform sampler2D uNrmTex;"));
    assert!(r.fs.contains("layout(binding = 4) uniform sampler2D uSpecTex;"));
    assert!(r.vs.starts_with("#version 460 core\n#extension GL_ARB_shader_draw_parameters : require\n"));
    assert!(r.vs.contains("void cxGlMain()"));

    assert_eq!(glsl_resolve_int("N", "#define N 99999999999\n"), None);
    assert_eq!(glsl_resolve_int("N", "#define N 7\n"), Some(7));
}

#[test]
fn glsl_viz_bindless_and_compute_refusals() {
    let units = BTreeMap::new();
    let vs = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";
    let viz_fs = "#version 460 core\nuniform int uViz;\nuniform vec4 uTint;\nlayout(location = 0) out vec4 frag;\n#ifdef CX_DECAL_WRITE\n#define uViz 0\n#endif\nvoid main() { frag = uTint; }\n";
    let r = glsl_translate_graphics(vs, viz_fs, &units, true, &[], 0, false, false);
    assert_eq!(r.error, None);
    assert!(r.fs.contains("    int cxVizLive;\n"));
    assert!(r.fs.contains("layout(constant_id = 1001) const bool cxVizOn = false;\n#define uViz (cxVizOn ? cxVizLive : 0)\n"));
    assert!(r.fs.contains("#undef uViz\n#define uViz 0"));

    let cs = glsl_translate_compute(
        "#version 460\nlayout(local_size_x = 1) in;\nuniform int uViz;\nvoid main() {}\n",
        &units,
        &[],
        0,
        false,
    );
    assert!(cs.error.as_deref().unwrap_or("").contains("uViz"));
}

#[test]
fn glsl_macro_declared_uniform_block_is_an_opaque() {
    let units = BTreeMap::new();
    // the block is declared through a macro, its binding point through another: the module has it, so the list must
    let cs = glsl_translate_compute(
        "#version 460\nlayout(local_size_x = 1) in;\n#define SKY_AT 7\n#define SKY_DECL layout(std140, binding = SKY_AT) uniform CxSky { vec4 v[4]; }\nSKY_DECL;\nvoid main() {}\n",
        &units,
        &[],
        0,
        false,
    );
    assert_eq!(cs.error, None);
    let sky: alloc::vec::Vec<_> = cs.opaques.iter().filter(|o| o.name == "CxSky").collect();
    assert_eq!(sky.len(), 1);
    assert_eq!((sky[0].set, sky[0].binding, sky[0].kind), (0, 7, BIND_UNIFORM_BLOCK));
    // a literal point reads the same; a macro that declares no block, or one whose point resolves to nothing, adds none
    let lit = glsl_translate_compute(
        "#version 460\nlayout(local_size_x = 1) in;\n#define A layout(std140, binding = 3) uniform Blk { vec4 v; }\n#define B layout(std140, binding = NOWHERE) uniform Lost { vec4 v; }\n#define C layout(location = 0)\nA;\nvoid main() {}\n",
        &units,
        &[],
        0,
        false,
    );
    assert_eq!(lit.error, None);
    assert!(lit.opaques.iter().any(|o| o.name == "Blk" && o.binding == 3 && o.kind == BIND_UNIFORM_BLOCK));
    assert!(!lit.opaques.iter().any(|o| o.name == "Lost"));
}

#[test]
fn toolchain_probe_policy_and_include_scanner() {
    let v13 = vk_make_api_version(0, 1, 3, 0);
    assert_eq!(v13, VK_API_VERSION_1_3);
    assert!(vk_version_at_least(v13, 1, 3, 0));
    assert!(!vk_version_at_least(VK_API_VERSION_1_0, 1, 3, 0));
    assert!(vk_version_at_least(vk_make_api_version(0, 1, 4, 0), 1, 3, 250));

    assert_eq!(tc_classify_vendor(VK_VENDOR_NVIDIA), VK_VENDOR_KIND_NVIDIA);
    assert_eq!(tc_classify_vendor(VK_VENDOR_AMD), VK_VENDOR_KIND_AMD);
    assert_eq!(tc_classify_vendor(VK_VENDOR_INTEL), VK_VENDOR_KIND_INTEL);
    assert_eq!(tc_vendor_name(VK_VENDOR_NVIDIA), b"NVIDIA Corporation");

    assert!(tc_device_type_rank(VK_DEV_TYPE_DISCRETE) > tc_device_type_rank(VK_DEV_TYPE_INTEGRATED));
    assert!(tc_score_device(VK_DEV_TYPE_INTEGRATED, v13, true, true) > tc_score_device(VK_DEV_TYPE_DISCRETE, v13, false, true));
    assert_eq!(tc_score_device(VK_DEV_TYPE_DISCRETE, VK_API_VERSION_1_0, true, true), -1);

    let uuid = [7u8; 16];
    assert!(tc_uuid_matches(&uuid, &uuid));
    assert!(!tc_uuid_matches(&uuid, &[8u8; 16]));
    assert!(!tc_uuid_matches(&uuid[..15], &uuid[..15]));

    let ok_req = TcDeviceRequirements {
        api_version: VK_API_VERSION_1_3,
        max_push_constants_size: 128,
        max_bindless_samplers: 4096,
        has_swapchain: 1,
        has_vk13_core: 1,
        has_draw_parameters: 1,
        has_draw_indirect_count: 1,
        has_timeline_semaphore: 1,
        has_shader_output_layer: 1,
        has_descriptor_indexing: 1,
        has_multi_draw_indirect: 1,
        has_draw_indirect_first_instance: 1,
        has_texture_compression_bc: 1,
        has_image_cube_array: 1,
        has_independent_blend: 1,
        has_robust_buffer_access: 1,
        has_geometry_shader: 1,
        has_graphics_compute_queue: 1,
        _pad: 0,
    };
    assert_eq!(tc_check_device_refusal(ok_req), TC_REFUSE_NONE);
    let mut bad_req = ok_req;
    bad_req.has_swapchain = 0;
    assert_eq!(tc_check_device_refusal(bad_req), TC_REFUSE_SWAPCHAIN);

    assert!(tc_is_no_usable_driver_result(VK_ERROR_INCOMPATIBLE_DRIVER));
    assert!(!tc_is_no_usable_driver_result(0));

    assert!(tc_has_unresolved_include(b"#version 450\n#include \"a.h\"\nvoid main(){}"));
    assert!(tc_has_unresolved_include(b"#version 450\n#include\"a.h\"\nvoid main(){}"));
    assert!(tc_has_unresolved_include(b"#version 450\n  #  include <a.h>\nvoid main(){}"));
    assert!(tc_has_unresolved_include(b"#version 450\n/*\n*/ #include \"a.h\"\nvoid main(){}"));
    assert!(!tc_has_unresolved_include(b"/*\n * #include \"SMAA.h\"\n */\n#version 450\nvoid main(){}"));
    assert!(!tc_has_unresolved_include(b"#version 450\n#include_next \"a.h\"\n"));

    let mut txt = *b"// dawn \xe2\x80\x94 dusk\n";
    tc_sanitize_ascii_in_place(&mut txt);
    assert!(txt.iter().all(|&b| b < 128));
    assert_eq!(tc_precompile_workers(100, 32), 12);
    assert_eq!(tc_precompile_workers(0, 8), 1);

    let mut hdr = [0u8; 20];
    hdr[0..4].copy_from_slice(&SPIRV_MAGIC.to_le_bytes());
    hdr[4..8].copy_from_slice(&SPIRV_VERSION_1_6.to_le_bytes());
    hdr[12..16].copy_from_slice(&10u32.to_le_bytes());
    assert!(tc_spirv_header_valid(&hdr));
    hdr[0] = 0;
    assert!(!tc_spirv_header_valid(&hdr));
}
