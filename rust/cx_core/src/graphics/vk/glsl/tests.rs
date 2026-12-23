extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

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

/// The units the fixtures' samplers take.
fn fixture_units() -> BTreeMap<String, u32> {
    [("uTex", 0), ("uNrmTex", 3), ("uSpecTex", 4)].into_iter().map(|(n, u)| (n.to_string(), u)).collect()
}

/// A pair as the fixtures ask for it: GL's depth, no pull, `tail` filled by a struct of `tail_bytes`.
fn pair(vs: &str, fs: &str, tail: &[PushTailMember<'_>], tail_bytes: i32) -> GlslProgramOut {
    glsl_translate_graphics(vs, fs, &fixture_units(), true, tail, tail_bytes, false, false)
}

fn opaque(name: &str, ty: &str, binding: u32, kind: u8) -> GlslOpaqueOut {
    GlslOpaqueOut { name: name.into(), ty: ty.into(), set: 0, binding, kind }
}

const BARE_VS: &str = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";

const LOOSE_VS: &str = "#version 460 core
layout(location = 0) in vec3 aPos;
uniform mat4 uVP;
uniform int uDrawBase;
uniform vec4 uPlanes[6], uTint;   // a comma list with an array
out vec2 vUV;
flat out int vDraw;
void main() { vDraw = gl_DrawID + uDrawBase; vUV = uPlanes[0].xy + uTint.xy; gl_Position = uVP * vec4(aPos, 1.0); }";

const LOOSE_FS: &str = "#version 460 core
flat in int vDraw;
in vec2 vUV;
uniform float uAlphaCut;
uniform vec4 uTint;
uniform float uGain = 2.0;
uniform sampler2D uTex;
uniform sampler2D uNrmTex, uSpecTex;
layout(binding = 26) uniform usampler2D uLightRec;
out vec4 frag;
void main() { frag = texture(uTex, vUV) * uTint * uGain + texture(uNrmTex, vUV) + texture(uSpecTex, vUV); if (frag.a < uAlphaCut) discard; }";

// The oracle of every test below: the literal declarations each rule must emit, written out by hand.

#[test]
fn loose_uniforms_varyings_and_samplers_of_a_pair() {
    let r = pair(LOOSE_VS, LOOSE_FS, &[], 0);
    assert_eq!(r.error, None);
    // both stages declare the one loose block: the union in vertex-stage order, the comma list and its array kept, deduped
    let blk = "layout(std140, binding = 4) uniform CxLoose {\n    mat4 uVP;\n    vec4 uPlanes[6];\n    vec4 uTint;\n    float uGain;\n};";
    let push_blk = "layout(push_constant) uniform CxBatch { int uDrawBase; float uAlphaCut; int uSsaoOn; float uAoDirect; int uDecal; int uSolid; int uOitGob; float uPull; };";
    assert!(r.vs.contains(blk) && r.fs.contains(blk));
    assert!(r.vs.contains(push_blk) && r.fs.contains(push_blk));
    assert!(!r.vs.contains("\nuniform ") && !r.fs.contains("\nuniform "));
    // the push values are not among the members
    assert_eq!(r.loose.len(), 4);
    assert_eq!((&*r.loose[1].ty, &*r.loose[1].name, &*r.loose[1].array), ("vec4", "uPlanes", "[6]"));
    assert!(r.initializers.iter().any(|s| s == "uGain = 2.0"));
    // vertex outputs take locations in declaration order, qualifiers kept; fragment inputs take them by name
    assert!(r.vs.contains("layout(location = 0) out vec2 vUV;"));
    assert!(r.vs.contains("layout(location = 1) flat out int vDraw;"));
    assert!(r.fs.contains("layout(location = 1) flat in int vDraw;"));
    assert!(r.fs.contains("layout(location = 0) in vec2 vUV;"));
    assert!(r.fs.contains("layout(location = 0) out vec4 frag;"));
    // unbound samplers take the table's units, a comma list split; a declared binding is kept and reported
    assert!(r.fs.contains("layout(binding = 0) uniform sampler2D uTex;"));
    assert!(r.fs.contains("layout(binding = 3) uniform sampler2D uNrmTex;"));
    assert!(r.fs.contains("layout(binding = 4) uniform sampler2D uSpecTex;"));
    assert!(r.fs.contains("layout(binding = 26) uniform usampler2D uLightRec;"));
    assert!(r.opaques.contains(&opaque("uLightRec", "usampler2D", 26, BIND_SAMPLED)));
    // the draw-parameters spelling, its extension right after #version; clip depth moved after the stage's own main
    assert!(r.vs.starts_with("#version 460 core\n#extension GL_ARB_shader_draw_parameters : require\n"));
    assert!(r.vs.contains("vDraw = gl_DrawIDARB + uDrawBase;"));
    assert!(r.vs.contains("void cxGlMain()") && r.vs.contains("gl_Position.z = (gl_Position.z + gl_Position.w) * 0.5;"));
}

#[test]
fn a_handle_construction_indexes_the_bindless_array() {
    let vs = "#version 460 core\nflat out int vDraw;\nvoid main() { vDraw = gl_InstanceID; gl_Position = vec4(0.0); }";
    let fs = "#version 460 core
#define CX_BINDLESS 1
#extension GL_ARB_bindless_texture : require
layout(std430, binding = 3) readonly buffer CxTexH { uint uTexH[]; };
uvec2 CxTexHandle(uint i) { return uvec2(i, 0u); }
#define uTex sampler2D(CxTexHandle(uTexH[(vDraw << 3) + 0]))
#define uPal(h) sampler2D(h)
flat in int vDraw;
out vec4 frag;
void main() { frag = texture(uTex, vec2(0.5)) + texture(uPal(uvec2(2u, 0u)), vec2(0.5)); }";
    let r = pair(vs, fs, &[], 0);
    assert_eq!(r.error, None);
    // by the handle's low word, through the parentheses of the table's widener; one over a uvec2 the stage hands it the same
    assert!(r.fs.contains("#define uTex cxTex2D[nonuniformEXT(cxTex2DAt((CxTexHandle(uTexH[(vDraw << 3) + 0])).x))]"));
    assert!(r.fs.contains("#define uPal(h) cxTex2D[nonuniformEXT(cxTex2DAt((h).x))]"));
    // an index past the seats the device has samples the zero texel; the count is a specialization constant, not text
    assert!(r.fs.contains("layout(constant_id = 1000) const uint cxBindlessCap = 1u;"));
    assert!(r.fs.contains("uint cxTex2DAt(uint i) { return i < cxBindlessCap ? i : 0u; }"));
    assert!(!r.fs.contains("GL_ARB_bindless_texture"));
    assert!(r.fs.contains("#extension GL_EXT_nonuniform_qualifier : require"));
    assert!(r.fs.contains("layout(set = 1, binding = 0) uniform sampler2D cxTex2D[];"));
    assert!(r.opaques.contains(&opaque("CxTexH", "CxTexH", 3, BIND_STORAGE_BLOCK)));
    assert!(!r.vs.contains("CxLoose") && !r.fs.contains("CxLoose"));
    assert!(r.vs.contains("vDraw = (gl_InstanceIndex - gl_BaseInstanceARB);"));
}

#[test]
fn a_push_tail_follows_the_fixed_members_and_an_unsound_one_is_refused() {
    fn m<'a>(glsl_type: &'a str, name: &'a str, at: i32, fill_kind: u8, fill_name: &'a str) -> PushTailMember<'a> {
        PushTailMember { glsl_type, name, at, fill_kind, fill_name }
    }
    let fs = "#version 460 core
uniform int uBias;
uniform float uDither;
uniform vec4 uTint;
layout(location = 0) out vec4 o;
void main() { o = uTint * uDither * float(uBias); }";
    let bias = m("int", "uBias", 0, PUSH_FILL_INT, "Int32");
    let dither = m("float", "uDither", 4, PUSH_FILL_FLOAT, "Single");
    let r = pair(BARE_VS, fs, &[bias.clone(), dither.clone()], 8);
    assert_eq!(r.error, None);
    assert!(r.fs.contains("float uPull; int uBias; float uDither; };"));
    // a pushed scalar is no loose member
    assert_eq!(r.loose.len(), 1);
    assert_eq!((&*r.loose[0].ty, &*r.loose[0].name, &*r.loose[0].array), ("vec4", "uTint", ""));

    let names: Vec<String> = (0..26).map(|i| format!("uOver{i}")).collect();
    let over: Vec<PushTailMember<'_>> =
        names.iter().enumerate().map(|(i, n)| m("float", n, i as i32 * 4, PUSH_FILL_FLOAT, "Single")).collect();
    let unsound: [(&str, &str, Vec<PushTailMember<'_>>, i32); 7] = [
        ("a member that is not a scalar", "uTint", vec![m("vec4", "uTint", 0, PUSH_FILL_OTHER, "Vector4")], 16),
        ("filled with another type", "uBias", vec![m("float", "uBias", 0, PUSH_FILL_INT, "Int32"), dither.clone()], 8),
        ("named by the fixed block", "uSolid", vec![m("int", "uSolid", 0, PUSH_FILL_INT, "Int32")], 4),
        ("declared twice", "twice", vec![bias.clone(), m("int", "uBias", 4, PUSH_FILL_INT, "Int32")], 8),
        ("not where the block puts it", "uDither", vec![bias.clone(), m("float", "uDither", 8, PUSH_FILL_FLOAT, "Single")], 8),
        ("a struct that is not the members", "struct", vec![bias, dither], 12),
        ("past the push range", "past", over, 26 * 4),
    ];
    for (what, names, tail, bytes) in unsound {
        let error = pair(BARE_VS, fs, &tail, bytes).error.unwrap_or_default();
        assert!(error.contains(names), "{what} is refused, naming it ({error})");
    }
}

#[test]
fn the_view_selector_is_a_macro_over_a_constant() {
    let fs = "#version 460 core
uniform int uViz;
uniform vec4 uTint;
layout(location = 0) out vec4 frag;
#ifdef CX_DECAL_WRITE
#define uViz 0
#endif
void main()
{
    float hot = 0.0;
    for (int i = 0; i < 4; i++) hot += 1.0;
    if (uViz == 51) { frag = vec4(hot, 0.0, 0.0, 1.0); return; }
    frag = uTint;
}";
    let r = pair(BARE_VS, fs, &[], 0);
    assert_eq!(r.error, None);
    // the block carries it under a name of its own, still reported under the one the stage declared
    assert!(r.fs.contains("    int cxVizLive;\n") && !r.fs.contains("int uViz;"));
    assert!(r.loose.iter().any(|l| (&*l.ty, &*l.name, &*l.array) == ("int", "uViz", "")));
    // false by default, so the ladder folds out; a stage that bakes the selector to 0 itself undefines the macro first
    assert!(r.fs.contains("layout(constant_id = 1001) const bool cxVizOn = false;\n#define uViz (cxVizOn ? cxVizLive : 0)\n"));
    assert!(r.fs.contains("#undef uViz\n#define uViz 0"));

    // a program that declares no selector gets neither the constant nor an undef
    let none = pair(
        BARE_VS,
        "#version 460 core\nlayout(location = 0) out vec4 frag;\n#define uViz 0\nvoid main() { frag = vec4(float(uViz)); }\n",
        &[],
        0,
    );
    assert_eq!(none.error, None);
    assert!(!none.fs.contains("cxVizOn") && !none.fs.contains("#undef uViz"));

    // a compute stage is not in the cache the backend rebuilds
    let cs = glsl_translate_compute(
        "#version 460\nlayout(local_size_x = 1) in;\nuniform int uViz;\nvoid main() { if (uViz == 1) { } }\n",
        &fixture_units(),
        &[],
        0,
        false,
    );
    assert!(cs.error.as_deref().unwrap_or("").contains("uViz"));
}

#[test]
fn what_a_stage_may_not_do_is_refused_by_name() {
    let error = |vs: &str, fs: &str| pair(vs, fs, &[], 0).error;
    let named = |vs: &str, fs: &str, name: &str| {
        let e = error(vs, fs).unwrap_or_default();
        assert!(e.contains(name), "refused, naming {name} ({e})");
    };
    named(BARE_VS, "#version 460 core\nuniform sampler2D uMystery;\nvoid main() { }\n", "uMystery");
    named(BARE_VS, "#version 460 core\nuniform float uDrawBase;\nvoid main() { }\n", "uDrawBase");
    let cube = "#version 460 core\nuniform uvec2 h;\nvoid main() { vec4 x = texture(sampler3D(h), vec3(0.0)); }\n";
    named(BARE_VS, cube, "sampler3D");
    // a server's stage counts its varyings' locations one by one: a huge count or place is refused, not counted
    let fs = "#version 460 core\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.0); }\n";
    named(&BARE_VS.replace("void", "out float x[2000000000];\nvoid"), fs, "locations");
    named(&BARE_VS.replace("void", "layout(location = 2000000000) out float y;\nvoid"), fs, "location 2000000000");
    // an array length past int's range is read as unknown, not as an overflow
    let over = error(&BARE_VS.replace("void", "#define N 99999999999\nout float z[N];\nvoid"), fs);
    assert!(over.is_none_or(|e| !e.contains("Overflow")));
    assert_eq!(glsl_resolve_int("N", "#define N 99999999999\n"), None);
    assert_eq!(glsl_resolve_int("N", "#define N 7\n"), Some(7));
}

#[test]
fn a_world_program_keeps_its_folded_depth_and_a_wash_is_pulled() {
    let none = BTreeMap::new();
    let world = |fs: &str, pull| glsl_translate_graphics(BARE_VS, fs, &none, false, &[], 0, pull, false);
    let plain = "#version 460 core\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    // a pulled stage runs its own main, then adds the push member to clip z; an unpulled one keeps its main as written
    let on = world(plain, true).vs;
    assert!(on.contains("void cxPullMain() { gl_Position = vec4(0.0); }"));
    assert!(on.contains("cxPullMain();\n    gl_Position.z += uPull;\n}"));
    let off = world(plain, false).vs;
    assert!(!off.is_empty() && !off.contains("cxPullMain"));
    // a content text's depth reads back as GL's from a world program; a caster or GUI program keeps GL's and reads its own
    let depth = "#version 460 core\nout vec4 o;\nvoid main() { o = vec4(cxGlFragZ); }\n";
    assert!(world(depth, false).fs.contains("o = vec4((1.0 - gl_FragCoord.z));"));
    let cast = glsl_translate_graphics(BARE_VS, depth, &none, true, &[], 0, false, false);
    assert!(cast.fs.contains("o = vec4(gl_FragCoord.z);"));
}

#[test]
fn the_opaque_list_of_the_loose_fixture() {
    let src = format!(
        "{LOOSE_FS}/* uniform sampler2D uGone; */\n// layout(binding = 9) uniform image2D uGoneToo;\n"
    );
    let at = |s: u32, n: u32| &src[s as usize..(s + n) as usize];
    let got: Vec<_> = glsl_scan_opaques(src.as_bytes())
        .iter()
        .map(|o| {
            let binding = (o.has_binding != 0).then_some(o.binding);
            (at(o.type_start, o.type_len), at(o.name_start, o.name_len), binding, o.bind_kind)
        })
        .collect();
    assert_eq!(
        got,
        [
            ("sampler2D", "uTex", None, BIND_SAMPLED),
            ("sampler2D", "uNrmTex", None, BIND_SAMPLED),
            ("sampler2D", "uSpecTex", None, BIND_SAMPLED),
            ("usampler2D", "uLightRec", Some(26), BIND_SAMPLED),
        ]
    );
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
    let sky: Vec<_> = cs.opaques.iter().filter(|o| o.name == "CxSky").collect();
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

#[test]
fn the_engine_block_takes_its_layout_from_the_macro_alone() {
    let stage = |layout: &str| {
        format!(
            "#version 460 core\n#ifndef CX_ENGBLK\n#define CX_ENGBLK std140\n#endif\nlayout({layout}, binding = 2) uniform CxEngine \
             {{ float uW[4]; int uN; }};\nlayout(location = 0) out vec4 o;\nvoid main() {{ o = vec4(uW[1], uN, 0.0, 1.0); }}\n"
        )
    };
    let fs = |layout: &str, scalar: bool| {
        let vs = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";
        let r = glsl_translate_graphics(vs, &stage(layout), &BTreeMap::new(), true, &[], 0, false, scalar);
        (r.fs, r.error)
    };
    let head = "#extension GL_EXT_scalar_block_layout : require\n#define CX_ENGBLK scalar\n";
    let (std, e) = fs("CX_ENGBLK", false);
    assert!(e.is_none() && !std.contains(head), "{e:?}");
    let (sc, e) = fs("CX_ENGBLK", true);
    assert!(e.is_none() && sc.contains(head) && sc.replace(head, "") == std, "the layout is in the text, and is all that differs");
    // a text that spells the layout itself is right where the bytes are std140 and refused where they are not
    assert!(fs("std140", false).1.is_none());
    assert_eq!(fs("std140", true).1.as_deref(), Some("block CxEngine is not laid out by CX_ENGBLK, which this device has as scalar"));
}
