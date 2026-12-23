//! The edits that make a program's own text out of a stage: a define after `#version`, the bindless rewrite, the lit
//! stage's deferred and hard-sun forms, and the grass vertex stage's records read by instance.

use alloc::format;
use alloc::string::String;

/// What a stage that samples by handle opens with.
pub const BINDLESS_PROLOGUE: &str = "#define CX_BINDLESS 1\n#extension GL_ARB_bindless_texture : require\n";

/// The handle table's binding, the shim's `SsboSlots.TexH`.
const TEX_HANDLES: u32 = 3;

/// The samplers a record carries a handle for, and the handle's place in its row.
const HANDLES: [(&str, u32); 8] = [
    ("uTex", 0),
    ("uFlowTex", 6),
    ("uNrmTex", 1),
    ("uSpecTex", 2),
    ("uRoughTex", 3),
    ("uHeightTex", 4),
    ("uIllumTex", 5),
    ("uAoTex", 7),
];

/// The define that compiles the sun's blocker search and disc into a stage, in `cx_ownlit_head.glsl`.
pub const SUN_SOFT: &str = "#define CX_SUN_SOFT 1";

/// `src` with `lines` right after its `#version` line, ahead of every other token, where an `#extension` must sit.
/// Unchanged without one.
pub fn after_version(src: &str, lines: &str) -> String {
    let feed = src.find("#version").and_then(|v| Some(v + src[v..].find('\n')?));
    match feed {
        Some(at) => insert(src, at + 1, lines),
        None => src.into(),
    }
}

/// `src` with `#define <define>` right after its `#version` line.
pub fn define(src: &str, define: &str) -> String {
    after_version(src, &format!("#define {define}\n"))
}

fn insert(src: &str, at: usize, text: &str) -> String {
    let mut out = String::with_capacity(src.len() + text.len());
    out.push_str(&src[..at]);
    out.push_str(text);
    out.push_str(&src[at..]);
    out
}

/// A lit fragment stage as the deferred twin: the walk's call sites out, the G-buffer outputs in.
pub fn deferred(fs: &str) -> String {
    after_version(fs, "#define CX_DEFERRED 1\n#define CX_GBUF_OUT 1\n")
}

/// [`deferred`] without the sun: `cx_defsun_cs` adds it once per visible pixel, or the area has none. The stock G-buffer
/// program's and every content pair's.
pub fn deferred_no_sun(fs: &str) -> String {
    define(&deferred(&without_sun_soft(fs)), "CX_DEFERRED_SUN 1")
}

/// A lit fragment stage whose sun is `CxSunTaps` alone: the two raw cascade samplers are not declared.
pub fn without_sun_soft(fs: &str) -> String {
    // the line's text is part of every such stage's cache key
    let off = "// CX-49: the soft sun filter is OFF -- too few fragment texture units for its raw cascade views";
    fs.replace(SUN_SOFT, off)
}

/// `src` without every `uniform sampler2D <name>;` and what follows it on its line.
fn undeclare(src: &str, name: &str) -> Option<String> {
    let decl = format!("uniform sampler2D {name};");
    let (mut out, mut rest) = (String::new(), src);
    while let Some(at) = rest.find(&decl) {
        let Some(feed) = rest[at..].find('\n') else { break };
        out.push_str(&rest[..at]);
        rest = &rest[at + feed + 1..];
    }
    if rest.len() == src.len() {
        return None;
    }
    out.push_str(rest);
    Some(out)
}

/// A fragment stage with its bound samplers read by the handles in its draw's record, so one multidraw spans every
/// texture in a class. The pair decides: `vs` has to write the record index the fragment reads, or a handle row would
/// come out of whatever it happens to hold. `fs` as it is when it does not, or declares no such sampler.
pub fn bindless(vs: &str, fs: &str) -> String {
    let mut bare: Option<String> = None;
    for (name, _) in HANDLES {
        bare = undeclare(bare.as_deref().unwrap_or(fs), name).or(bare);
    }
    let Some(bare) = bare else { return fs.into() };
    if !bare.contains("#version") || !bare.contains("flat in int vDraw;") || !vs.contains("flat out int vDraw;") {
        return fs.into();
    }
    let mut head = format!(
        "{BINDLESS_PROLOGUE}layout(std430, binding = {TEX_HANDLES}) readonly buffer CxTexH {{ uint uTexH[]; }};\n\
         uvec2 CxTexHandle(uint i) {{ return uvec2(i, 0u); }}\n"
    );
    for (name, slot) in HANDLES {
        head.push_str(&format!("#define {name} sampler2D(CxTexHandle(uTexH[(vDraw << 3) + {slot}]))\n"));
    }
    // an #extension precedes every other token; the defines are read where they expand, far below vDraw's declaration
    after_version(&bare, &head)
}

/// What stands in for the grass stages' vertex inputs: the three instance vec4 read from the scatter's records (binding
/// `SsboSlots.GrassInst`) at the instance index, and the card's six corners as (side, z, u).
const GRASS_RECORD: &str = "\
layout(std430, binding = 15) readonly buffer CxGrassInst { vec4 uGrassInst[]; };
#define iPos uGrassInst[gl_InstanceIndex * 3]
#define iParam uGrassInst[gl_InstanceIndex * 3 + 1]
#define iNrm uGrassInst[gl_InstanceIndex * 3 + 2]
const vec3 cxGrassTpl[6] = vec3[6](vec3(-1.0, 0.0, 0.0), vec3(1.0, 0.0, 1.0), vec3(1.0, 1.0, 1.0), \
vec3(-1.0, 0.0, 0.0), vec3(1.0, 1.0, 1.0), vec3(-1.0, 1.0, 0.0));
#define aPos (cxGrassTpl[gl_VertexID % 6].x * (gl_VertexID < 6 ? vec3(0.5, 0.0, 0.0) : vec3(0.0, 0.5, 0.0)) \
+ vec3(0.0, 0.0, cxGrassTpl[gl_VertexID % 6].y))
#define aUV vec2(cxGrassTpl[gl_VertexID % 6].z, cxGrassTpl[gl_VertexID % 6].y)
";

/// The length of the grass vertex input declared at the head of `s`, its line's end included.
fn grass_input(s: &str) -> Option<usize> {
    let rest = s.strip_prefix("layout(location = ")?;
    let rest = rest.strip_prefix(['0', '1', '2', '3', '4'])?.strip_prefix(") in vec")?;
    let rest = rest.strip_prefix(['2', '3', '4'])?.strip_prefix(' ')?;
    let rest = ["aPos;", "aUV;", "iPos;", "iParam;", "iNrm;"].iter().find_map(|n| rest.strip_prefix(n))?;
    Some(s.len() - rest.len() + rest.find('\n')? + 1)
}

/// A grass vertex stage with its vertex inputs replaced by [`GRASS_RECORD`]: a pipeline here takes one vertex stream, and
/// the scatter's is a second.
pub fn instanced(vs: &str) -> String {
    let (mut out, mut rest, mut first) = (String::with_capacity(vs.len() + GRASS_RECORD.len()), vs, true);
    while let Some(at) = rest.find("layout(location = ") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match grass_input(rest) {
            Some(n) => {
                if core::mem::take(&mut first) {
                    out.push_str(GRASS_RECORD);
                }
                rest = &rest[n..];
            }
            None => {
                out.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
