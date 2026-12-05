// The visibility accumulator: this frame's blurred estimate blended over the reprojected history, so a
// one-slice horizon per frame averages into a quiet one. The history carries the view distance it was
// computed at, which is the disocclusion test, and the blend is clamped into the estimate's own 3x3 range
// so stale history cannot outvote the frame.
#version 460 core
in vec2 vUV;
out vec2 frag;
layout(binding = 1) uniform sampler2D uSrc;      // this frame's visibility, blurred
layout(binding = 2) uniform sampler2D uHist;     // last frame's (visibility, view distance), LINEAR
#include "cx_ssaolib.glsl"
// A history view distance this far from the pixel's own, as a share of it, is another surface.
const float CX_AO_DISOCCLUDE = 0.1;
// ponytail: a fixed pad on the neighbourhood, not a variance clip -- a tight clamp on a six-fetch
// estimate yanks the history every frame at edges where the depth-aware blur left the 3x3 unsmoothed.
const float CX_AO_CLAMP_PAD = 0.1;

// Where the pixel at `uv` sat last frame, in this target's uv: the camera velocity pass's own expression
// (previous minus current, the current unjittered) in uv rather than render pixels.
vec2 CxAoPrevUv(vec2 uv, float worldDepth)
{
    vec4 ndc = vec4(uv * 2.0 - 1.0, worldDepth, 1.0);
    vec4 prev = uReproj * ndc;
    if (abs(prev.w) < 1e-6) return uv;
    vec2 v = prev.xy / prev.w - (ndc.xy - uJitter);
    if (any(isnan(v)) || any(isinf(v))) v = vec2(0.0);
    return uv + clamp(v, vec2(-2.0), vec2(2.0)) * 0.5;
}

void main()
{
    ivec2 ssz = textureSize(uSrc, 0), dsz = textureSize(uDepth, 0);
    float worldDepth = textureLod(uDepth, vUV, 0.0).r;
    // the world's depth is reversed, so nothing at all (the sky) reads 0 and has no distance to test
    if (worldDepth <= 0.0) { frag = vec2(ssz == dsz ? textureLod(uSrc, vUV, 0.0).r : 1.0, 0.0); return; }
    float dist = CxViewDist(worldDepth);
    float raw;
    if (ssz == dsz)
    {
        raw = textureLod(uSrc, vUV, 0.0).r;
    }
    else
    {
        vec2 sp = vUV * vec2(ssz) - 0.5;
        ivec2 base = ivec2(floor(sp));
        vec2 f = sp - vec2(base);
        float tol = max(0.05 * dist, 0.05);
        float sum = 0.0, wsum = 0.0, near = 1.0, best = 1e30;
        for (int i = 0; i < 4; i++)
        {
            ivec2 o = ivec2(i & 1, i >> 1);
            ivec2 tap = clamp(base + o, ivec2(0), ssz - 1);
            float v = texelFetch(uSrc, tap, 0).r;
            float td = textureLod(uDepth, (vec2(tap) + 0.5) / vec2(ssz), 0.0).r;
            float dz = td > 0.0 ? abs(CxViewDist(td) - dist) : 1e20;
            if (dz < best) { best = dz; near = v; }
            float bw = (o.x == 0 ? 1.0 - f.x : f.x) * (o.y == 0 ? 1.0 - f.y : f.y);
            float wTap = bw * max(1.0 - dz / tol, 0.0);
            sum += v * wTap;
            wsum += wTap;
        }
        raw = wsum > 0.0 ? sum / wsum : near;
    }
    float w = uWeight;
    if (w <= 0.0 || dist <= 0.0) { frag = vec2(raw, dist); return; }
    vec2 huv = CxAoPrevUv(vUV, worldDepth);
    if (any(lessThan(huv, vec2(0.0))) || any(greaterThan(huv, vec2(1.0)))) { frag = vec2(raw, dist); return; }
    ivec2 hsz = textureSize(uHist, 0);
    vec2 h = textureLod(uHist, huv, 0.0).rg;
    // the depth test reads the NEAREST texel: LINEAR blends near and far at a silhouette and would reject
    // every edge pixel every frame
    float hd = texelFetch(uHist, clamp(ivec2(huv * vec2(hsz)), ivec2(0), hsz - 1), 0).g;
    w *= 1.0 - clamp(abs(hd - dist) / (CX_AO_DISOCCLUDE * max(dist, 1e-3)), 0.0, 1.0);
    // by uv like every other term here: a viewport origin the pass inherits is not in the texel grid
    ivec2 pix = ivec2(vUV * vec2(ssz));
    vec2 inv = 1.0 / vec2(ssz);
    vec4 g0 = textureGather(uSrc, vec2(pix) * inv, 0);
    vec4 g1 = textureGather(uSrc, (vec2(pix) + 1.0) * inv, 0);
    float c0 = texelFetch(uSrc, clamp(pix + ivec2(-1, 1), ivec2(0), ssz - 1), 0).r;
    float c1 = texelFetch(uSrc, clamp(pix + ivec2( 1,-1), ivec2(0), ssz - 1), 0).r;
    vec4 lo = min(g0, g1), hi = max(g0, g1);
    float mn = min(min(raw, min(c0, c1)), min(min(lo.x, lo.y), min(lo.z, lo.w)));
    float mx = max(max(raw, max(c0, c1)), max(max(hi.x, hi.y), max(hi.z, hi.w)));
    frag = vec2(mix(raw, clamp(h.r, mn - CX_AO_CLAMP_PAD, mx + CX_AO_CLAMP_PAD), w), dist);
}
