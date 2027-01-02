// Dedicated deferred sun pass (16x16 compute): evaluates CxSunShadow PCSS + direct sun diffuse,
// subsurface scatter and specular/coat/sheen lobes once per visible G-buffer pixel instead of
// per overdrawn fragment in the opaque/cutout G-buffer pass. Runs on dry/rain outdoor frames;
// snow frames keep sun inline in LitDeferred so snow scatter/sparkle stays bit-exact.
#version 460 core
layout(local_size_x = 16, local_size_y = 16) in;

#define CX_NO_SYNTH 1
#define CX_LIT_MATERIAL 1
#define CX_STRANDS_LIT 1
#define CX_SUN_SOFT 1
#define CX_KIND_LIGHT 1

vec2 cxPixel;
#define CX_PIXEL cxPixel
#define CX_CLUSTER_XY ((cxPixel - uTile.xy) / uTile.zw)
#define CX_CLUSTER_FRAG

#include "cx_pass.glsl"
#include "cx_ssr.glsl"
#include "cx_drawbuf.glsl"
#include "cx_chartbuf.glsl"
#include "cx_gbuf.glsl"
#include "cx_localshadow.glsl"
#include "cx_sunshadow.glsl"
#include "cx_lightfrag.glsl"
#include "cx_skinsun.glsl"
#include "cx_material.glsl"
#include "cx_defblk.glsl"
#include "cx_defface.glsl"

layout(binding = 3) uniform usampler2D uGb0;
layout(binding = 4) uniform usampler2D uGb1;
layout(binding = 5) uniform usampler2D uGb2;
layout(binding = 23) uniform usampler2D uGb3;
layout(binding = 7) uniform sampler2D uGbDepth;
layout(rgba16f, binding = 0) uniform image2D uHdr;

void main()
{
    if (dot(uAreaDiffuse, uAreaDiffuse) <= 0.0) return;
    if (any(greaterThanEqual(gl_GlobalInvocationID.xy, uvec2(uRect.zw)))) return;
    ivec2 p = ivec2(gl_GlobalInvocationID.xy) + uRect.xy;
    uvec4 g0 = texelFetch(uGb0, p, 0);
    if ((g0.x & CX_GB_DEFERRED_SUN) == 0u) return;

    float ndcZ = texelFetch(uGbDepth, p, 0).r;
    float viewDepth = CxDepthViewZ(ndcZ, uProj);
    CxGbuf g;
    if (!CxGbufReadHead(g0, viewDepth, uGbDepth, p, uProj, g)) return;

    cxPixel = vec2(p) + 0.5;
    vec4 h = uInvVp * vec4(2.0 * (cxPixel - vec2(uRect.xy)) / vec2(uRect.zw) - 1.0, ndcZ, 1.0);
    if (!(abs(h.w) > 1e-6)) return;
    vec3 worldPos = h.xyz / h.w;

    cxFragNormal = (g.flags & CX_GB_NORMALMAP) != 0u;
    float sunDot = dot(g.N, uAreaDir);
    float sunRaw = clamp(sunDot, 0.0, 1.0);
    float sunNdl = CxWrap(sunDot, uWrapN);
    float sunGate = CxSunShadowGate(sunNdl, sunDot, uSss, 0.0);
    uint g3 = uLayers.x != 0 ? texelFetch(uGb3, p, 0).r : 0u;
    if (uLayers.y != 0) cxKind = CxGbMarkOf(g3, cxKindOwn);
    bool skin = CxSkinOn();   // its red and what comes through a thin part lie outside the gate, with a lookup of their own
    if (!(sunGate > 0.0) && !skin) return;

    cxShadowNg = CxPlaneNormal(CxDefFace(uGbDepth, p, ndcZ, worldPos), g.N);
    cxRecvShadow = (g.flags & CX_GB_NOSHADOW) != 0u ? 0.0 : 1.0;
    float sunVis = (g.flags & CX_GB_NOSHADOW) != 0u ? 1.0 : CxSunShadow(worldPos, g.N, sunGate, sunRaw);
    if (!(sunVis > 0.0) && !skin) return;

    CxGbufFade(texelFetch(uGb2, p, 0).r, g);
    cxSurfFade = g.surfFade;
    float sunFade = CxSurfFade(uAreaDir);

    vec3 sun = uAreaDiffuse * (sunNdl * sunVis * sunFade);
    vec3 sunSss = uAreaDiffuse * (sunVis * max(sunDot + uSss.x, 0.0) * uSss.y);
    if (skin) sunSss = CxSkinSun(sunSss, worldPos, g.N, sunDot, sunVis);
    vec3 sunSpecIn = uAreaDiffuse * (CxWrap(sunDot, 0.0) * sunVis * sunFade);

    vec3 sunSpec = vec3(0.0);
    if (sunSpecIn != vec3(0.0))
    {
        vec3 V = normalize(uEyePos - worldPos);
        cxModern = (g.flags & CX_GB_STOCKLOBE) != 0u ? 0.0 : 1.0;
        cxFresnel = g.fresnel;
        vec4 sheen = uDraw[g.slot].ext1;
        vec3 tint = vec3(0.0);
        if (uLayers.x != 0)
        {
            sheen = CxGbClothOf(g3, sheen);
            tint = CxGbStrandTint(g3, g.spec, g.specC);   // before g.specC is read as the pixel's F0
        }
        cxSpecScale = CxSpecScaleOf(g.specC, max(dot(g.N, V), 0.0), g.rough, g.coat);
        cxF0 = g.specC; cxSpec = g.spec;
        cxCoat = g.coat; cxCoatRough = g.coatRough;
        CxSheenOf(sheen, cxSheen, cxSheenRough);
        if (uLayers.z != 0)
        {
            CxGbStrand strand = CxGbStrandOf(g3, g0.x);
            CxStrandSet(strand.dir, strand.strength, strand.rough, tint, max(dot(g.N, V), 0.0));
        }
        sunSpec = sunSpecIn * CxLoopSpec(CxSpecLobe(g.N, V, uAreaDir, g.rough, g.spec), g.N, V, uAreaDir);
    }

    CxGbufWeights(texelFetch(uGb1, p, 0), g);
    vec3 add = g.diffT * (sun + sunSss) + g.specT * sunSpec;
    if (add == vec3(0.0)) return;
    vec4 hdr = imageLoad(uHdr, p);
    imageStore(uHdr, p, vec4(CxLitFloor(hdr.rgb + add), hdr.a));
}
