#include "cx_oitweight.glsl"
#ifdef CX_DECAL_WRITE
// the decal layer's writer: location 1 is its surface pair (prepass depth, decal view depth), never revealage; 2 and 3
// a content pair's own normal and (spec, rough, metal), coverage-weighted
layout(location = 1) out vec2 oDecalSurf;
layout(location = 2) out vec4 oDecalNrm;
layout(location = 3) out vec4 oDecalPbr;
float oReveal;
#elif defined(CX_DEPTH_ONLY)
// CX-303: a content pair's depth twin writes the prepass's vis-ID on location 1, as the plain depth stages do
#include "cx_idout.glsl"
float oReveal;
#elif defined(CX_GLASS)
float oReveal;   // location 1 is the reactive mask (cx_reactive): glass is never accumulated
#else
layout(location = 1) out float oReveal;
#endif
uniform int uOit;
#if defined(CX_DEFERRED) || defined(CX_GLASS)
#define uOit 0           // the deferred twin and glass never accumulate
#endif
uniform sampler2D uOitDepth;
uniform ivec2 uOitDim;   // (head-table stride in pixels, node capacity)
uniform int uOitGob;     // the batch's object id (1..255, 0 = none): one object composites as ONE layer
// The view depth behind the front blended surface past which exp(-12 dz) leaves a layer under 0.14% of its weight.
#define CX_OIT_BURIED 0.55
vec4 CxOitOutDz(vec4 c, float dz)
{
    if (uOit == 0) { oReveal = 1.0; return c; }
    float a = clamp(c.a, 0.0, 1.0);
    // View-space depth decay anchored to the frontmost blended surface in uOitDepth (reversed-Z: fd > gl_FragCoord.z
    // means this fragment lies behind it). Relative dz gives strong front-over-back separation within a tree crown at
    // any camera distance without overflowing Rgba16F.
    float z = 1.0 / max(gl_FragCoord.w, 1e-5);
    if (dz < 0.0)
    {
        float fd = texelFetch(uOitDepth, ivec2(gl_FragCoord.xy), 0).r;
        dz = fd > gl_FragCoord.z && fd > 1e-6 ? z * (1.0 - gl_FragCoord.z / fd) : 0.0;
    }
    float w = CxOitWeight(a, z, dz);
    oReveal = a;
    return vec4(c.rgb * a, a) * w;
}
vec4 CxOitOut(vec4 c)
{
    return CxOitOutDz(c, -1.0);
}
