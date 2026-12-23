//! The dispatches whose text is written here, in Vulkan GLSL and out of content's reach, rather than in a shader file: the
//! caster culls, the occlusion pass's depth copy, the reflections' dry scan and the base of their half-size hi-Z.

use alloc::format;
use alloc::string::String;

use super::Log;
use super::source::get;
use crate::alloy::pass::lighting::types::CASTER_FACE_CONE_SLOPE;

/// One thread per staged draw. A survivor appends into its batch's own output region with an `atomicAdd`, so every batch
/// keeps its boundaries and only its interior order moves. Both view tests are the CPU reference's, term for term, and
/// the cone test is conservative by construction: admitting a caster a face cannot see costs a depth draw, rejecting one
/// it can see deletes a shadow.
const CASTER_VIEW: &str = r#"#version 460 core
layout(local_size_x = 64) in;   // GroupSize

layout(std430, binding = 9) readonly buffer CxCullSphere { vec4 uSph[]; };
layout(std430, binding = 12) readonly buffer CxCastSphere { vec4 uCast[]; };
layout(std430, binding = 8) readonly buffer CxGatherSrc  { uint uSrc[]; };
layout(std430, binding = 10) writeonly buffer CxGatherCmd { uint uCmd[]; };
layout(std430, binding = 11) buffer CxGatherCount         { uint uCnt[]; };
@BLOCK@@CULLS@void main()
{
    uint i = gl_GlobalInvocationID.x;
    if (i >= uint(uDrawN)) return;
    uint b = i * 11u;
    // #305: the set filter, ahead of the cull and NOT gated on uCull -- which half of the split a
    // caster belongs in is what the two arrays' contents mean, not a cull /shadow gather 0 may waive.
    if (uSet == 1 && uSrc[b + 6u] != 0u) return;
    if (uSet == 2 && uSrc[b + 6u] == 0u) return;
    int slot = int(uSrc[b + 3u]);
    // a slot above the bound generation's own count has no colour-cull bound in it: exempt, not zero
    vec4 s = slot < uSphN ? uSph[slot] : vec4(0.0, 0.0, 0.0, 1e30);
    // a bound the colour cull exempts (posed skin, dangly, displacing) takes the caster's geometric
    // sphere, pose slack included; only a slot with neither stays never reach-culled
    if (s.w >= 1e29) { vec4 g = uCast[slot]; if (g.w > 0.0 && g.w < 1e29) s = g; }
    if (uCull != 0 && s.w < 1e29)
    {
        float r = s.w;
        vec3 d = s.xyz - uFocus;
        float t = dot(d, uDir);
        bool offAxis, offEnds, rx = uRx != 0;
        vec3 p1 = s.xyz; float r0 = r, r1 = r;
        if (uPoint != 0)
        {
            float dSq = dot(d, d);
            offAxis = dSq > (uReach + r) * (uReach + r);
            if (offAxis) return;
            offEnds = CxFaceCulls(d, dSq, t, r);
            if (offEnds) return;
            // the tangent cone from the light, out to its reach; a light inside the caster keeps it
            if (rx)
            {
                float dist = sqrt(dSq);
                if (dist <= r) rx = false;
                else { float k = 1.0 / (dist - r); r0 = r * dist * k; r1 = r * uReach * k; p1 = uFocus + d * (uReach / dist); }
            }
        }
        else
        {
            vec3 perp = d - t * uDir;
            offAxis = dot(perp, perp) > (uReach + r) * (uReach + r);
            offEnds = abs(t) > uAlong + r;
            if (offAxis || offEnds) return;
            if (rx) p1 = s.xyz + uDir * max(0.0, uAlong - t);
        }
        if (rx && CxShadowMisses(s.xyz, r0, p1, r1)) { atomicAdd(uCnt[uGroups], 1u); return; }
    }@LOD@    uint o = uSrc[b + 5u] + atomicAdd(uCnt[uSrc[b + 4u]], 1u);
    uint q = o * 5u;
    uCmd[q] = cnt;                 // count, at this view's detail level
    uCmd[q + 1u] = 1u;             // instanceCount
    uCmd[q + 2u] = first;          // firstIndex, in INDICES
    uCmd[q + 3u] = uSrc[b + 2u];   // baseVertex
    uCmd[q + 4u] = uint(slot);     // baseInstance IS the ownership slot the depth stages read uDraw at
}"#;

/// [`CASTER_VIEW`]'s tests, term for term, with the view's parameters read out of the view table and one thread per (draw,
/// view) pair. A survivor's command region is its batch's staged region scaled by the chunk's view count, and its
/// `baseInstance` packs the view-table index above the ownership slot, for routing by `gl_Layer`.
const CASTER_LAYERS: &str = r#"#version 460 core
layout(local_size_x = 64, local_size_y = 1) in;   // GroupSize

layout(std430, binding = 9) readonly buffer CxCullSphere { vec4 uSph[]; };
layout(std430, binding = 12) readonly buffer CxCastSphere { vec4 uCast[]; };
layout(std430, binding = 8) readonly buffer CxGatherSrc  { uint uSrc[]; };
layout(std430, binding = 10) writeonly buffer CxGatherCmd { uint uCmd[]; };
layout(std430, binding = 11) buffer CxGatherCount         { uint uCnt[]; };
@VIEWS@@BLOCK@@CULLS@void main()
{
    uint i = gl_GlobalInvocationID.x;
    uint vi = gl_GlobalInvocationID.y;
    if (i >= uint(uDrawN) || vi >= uint(uViewN)) return;
    uint b = i * 11u;
    vec4 vc = uViewTbl[vi].c;
    int set = int(vc.z);
    if (set == 1 && uSrc[b + 6u] != 0u) return;
    if (set == 2 && uSrc[b + 6u] == 0u) return;
    int slot = int(uSrc[b + 3u]);
    vec4 s = slot < uSphN ? uSph[slot] : vec4(0.0, 0.0, 0.0, 1e30);
    if (s.w >= 1e29) { vec4 g = uCast[slot]; if (g.w > 0.0 && g.w < 1e29) s = g; }
    if (uCull != 0 && s.w < 1e29)
    {
        float r = s.w;
        vec3 d = s.xyz - uViewTbl[vi].a.xyz;
        float reach = uViewTbl[vi].a.w;
        vec3 dir = uViewTbl[vi].b.xyz;
        float t = dot(d, dir);
        bool offAxis, offEnds, rx = uRx != 0 && vc.x != 0.0;
        vec3 p1 = s.xyz; float r0 = r, r1 = r;
        if (vc.y != 0.0)
        {
            float dSq = dot(d, d);
            offAxis = dSq > (reach + r) * (reach + r);
            if (offAxis) return;
            offEnds = CxFaceCulls(d, dSq, t, r);
            if (offEnds) return;
            if (rx)
            {
                float dist = sqrt(dSq);
                if (dist <= r) rx = false;
                else { float k = 1.0 / (dist - r); r0 = r * dist * k; r1 = r * reach * k; p1 = uViewTbl[vi].a.xyz + d * (reach / dist); }
            }
        }
        else
        {
            vec3 perp = d - t * dir;
            offAxis = dot(perp, perp) > (reach + r) * (reach + r);
            offEnds = abs(t) > uViewTbl[vi].b.w + r;
            if (offAxis || offEnds) return;
            if (rx) p1 = s.xyz + dir * max(0.0, uViewTbl[vi].b.w - t);
        }
        if (rx && CxShadowMisses(s.xyz, r0, p1, r1)) { atomicAdd(uCnt[uGroups], 1u); return; }
    }@LOD@    uint o = uSrc[b + 5u] * uint(uViewN) + atomicAdd(uCnt[uSrc[b + 4u]], 1u);
    uint q = o * 5u;
    uCmd[q] = cnt;                 // count, at this view's detail level
    uCmd[q + 1u] = 1u;             // instanceCount
    uCmd[q + 2u] = first;          // firstIndex, in INDICES
    uCmd[q + 3u] = uSrc[b + 2u];   // baseVertex
    uCmd[q + 4u] = uint(slot) | (vi << 18u);   // baseInstance = ownership slot | view index
}"#;

/// The detail pick both take from this one text. The thresholds are bounds, not pixels: the CPU has divided its two pixel
/// thresholds by the view's world units per shadow texel, so the pick is two compares. `lq` is the caster's own bound,
/// over its distance from the light for a cube face, whose texels grow with it. Level 2 falls back to level 1 and then to
/// the base run, so a level the simplifier declined bakes the finer one and never nothing; thresholds of 0 and a bound
/// exempt from the cull keep the base run. It leaves `cnt` and `first` declared for the command write.
const CASTER_DETAIL: &str = r#"
        uint cnt = uSrc[b], first = uSrc[b + 1u], lvl = 0u;
        if (cnt != 0u && @R1@ > 0.0)
        {
            float lq = @POINT@ ? s.w / max(length(s.xyz - @FOCUS@), 1e-4) : s.w;
            if (lq < @R1@)
            {
                uint c1 = uSrc[b + 7u], c2 = uSrc[b + 9u];
                if (lq < @R2@ && c2 != 0u) { cnt = c2; first = uSrc[b + 10u]; lvl = 2u; }
                else if (c1 != 0u) { cnt = c1; first = uSrc[b + 8u]; lvl = 1u; }
            }
        }
        atomicAdd(uCnt[uint(uGroups) + 1u + lvl], cnt / 3u);
"#;

/// The caster cull of one view, or of a table of them.
pub fn caster_cull(layers: bool, log: &mut dyn Log) -> String {
    let (text, [focus, point, r1, r2]) = if layers {
        (CASTER_LAYERS, ["uViewTbl[vi].a.xyz", "vc.y != 0.0", "uViewTbl[vi].d.x", "uViewTbl[vi].d.y"])
    } else {
        (CASTER_VIEW, ["uFocus", "uPoint != 0", "uLodR1", "uLodR2"])
    };
    let detail = CASTER_DETAIL.replace("@FOCUS@", focus).replace("@POINT@", point).replace("@R1@", r1).replace("@R2@", r2);
    text.replace("@VIEWS@", &get("cx_viewtbl.glsl", log))
        .replace("@BLOCK@", &get("cx_gatherblk.glsl", log))
        .replace("@CULLS@", &get("cx_recvcull.glsl", log))
        .replace("@LOD@", &detail)
        .replace("@SLOPE@", &format!("{CASTER_FACE_CONE_SLOPE}"))
}

/// The full-size prepass depth into the half-size target, so the occlusion horizon and the blur's `textureGather` read
/// aligned half-size depth.
pub const HALF_DEPTH: &str = r#"#version 460 core
layout(local_size_x = 8, local_size_y = 8) in;
layout(binding = 0) uniform sampler2D uDepth;
layout(r32f, binding = 0) uniform writeonly image2D uHalf;
void main()
{
    ivec2 p = ivec2(gl_GlobalInvocationID.xy), sz = imageSize(uHalf);
    if (any(greaterThanEqual(p, sz))) return;
    ivec2 q = min(p * 2 + 1, textureSize(uDepth, 0) - 1);
    imageStore(uHalf, p, vec4(texelFetch(uDepth, q, 0).r, 0.0, 0.0, 0.0));
}
"#;

/// Does any texel of the reflection record carry a reflective weight above the threshold under the roughness cap? One word
/// ORed into the ring's device word.
const DRY_SCAN: &str = r#"#version 460 core
layout(local_size_x = @GROUP@, local_size_y = @GROUP@) in;
layout(binding = 0) uniform sampler2D uRecN;
layout(binding = 1) uniform sampler2D uRecW;
layout(std430, binding = 8) writeonly buffer CxReadbackOut { uint uOut[]; };
layout(push_constant) uniform CxSsrDryPush { float uCap; };
shared uint sHit;
void main()
{
    if (gl_LocalInvocationIndex == 0u) sHit = 0u;
    barrier();
    ivec2 p = ivec2(gl_GlobalInvocationID.xy), sz = textureSize(uRecW, 0);
    if (all(lessThan(p, sz)) && sHit == 0u)
    {
        vec3 w = texelFetch(uRecW, p, 0).rgb;
        if (max(w.r, max(w.g, w.b)) > 0.005)
        {
            vec4 r = texelFetch(uRecN, p, 0);
            if (r.w > 0.0 && r.z < uCap) atomicOr(sHit, 1u);
        }
    }
    barrier();
    if (gl_LocalInvocationIndex == 0u && sHit != 0u) atomicOr(uOut[0], 1u);
}
"#;

/// The dry scan at workgroup side `group`.
pub fn dry_scan(group: u32) -> String {
    DRY_SCAN.replace("@GROUP@", &format!("{group}"))
}

const HIZ_BASE: &str = "\
CxV CxBase(ivec2 p, ivec2 sz)
{
    float d = texelFetch(uSrc, p, 0).r;
    return (uNf.x + d * (uNf.y - uNf.x)) / (uNf.x * uNf.y);
}";

const HIZ_HALF_BASE: &str = "\
CxV CxInvZ(float d) { return (uNf.x + d * (uNf.y - uNf.x)) / (uNf.x * uNf.y); }
CxV CxBase(ivec2 p, ivec2 sz)
{
    ivec2 lim = textureSize(uSrc, 0) - ivec2(1);
    ivec2 sp = p * 2;
    return max(max(CxInvZ(texelFetch(uSrc, min(sp, lim), 0).r),
                   CxInvZ(texelFetch(uSrc, min(sp + ivec2(1, 0), lim), 0).r)),
               max(CxInvZ(texelFetch(uSrc, min(sp + ivec2(0, 1), lim), 0).r),
                   CxInvZ(texelFetch(uSrc, min(sp + ivec2(1, 1), lim), 0).r)));
}";

/// The downsampler's hi-Z `src` with a base that reduces the full-size depth by a 2x2 max straight into half-size level 0,
/// for the coarser block details that never read the full-size level. `None` for a text with no base of the shipped shape.
pub fn half_base(src: &str) -> Option<String> {
    let src = src.replace("\r\n", "\n");
    src.contains(HIZ_BASE).then(|| src.replace(HIZ_BASE, HIZ_HALF_BASE))
}
