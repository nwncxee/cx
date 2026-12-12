// The client's Sharpen video option as a display-space post-stack stage, matching stock inc_postpr_shrp.shd:
// asymmetric edge darkening with global lift, desktop view-distance attenuation, alpha-boundary guard,
// staircase-corner sharpening suppression, and stock's built-in edge AA when no Alloy anti-aliaser is active.

#include "cx_depthlin.glsl"

// inc_postpr_shrp.shd's own dials: fSharpenModifier, fSharpenTreshold, fSharpenBrightness,
// fSharpenRange, desktop distance falloff (0.075), and the orthographic fallback (0.75).
const float CX_SH_AMOUNT = 0.065;
const float CX_SH_THRESH = 0.004;
const float CX_SH_LIFT   = 0.3;
const float CX_SH_RANGE  = 0.15;
const float CX_SH_DEPTH  = 0.75;
const float CX_SH_DEPTH_FALLOFF = 0.075;
const float CX_SH_AA_CAP = 0.333333;

uniform vec2 uDepthLin;  // (DepthB, DepthA) for CxDepthViewZ; y <= 0 falls back to CX_SH_DEPTH
uniform float uSharpAa;  // 1 when no Alloy anti-aliaser ran or is queued this frame, else 0

float CxSharpLuma(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }

vec4 CxStage(vec4 c)
{
    ivec2 sz = textureSize(uSrc, 0), last = sz - 1;
    ivec2 pix = clamp(ivec2(vUV * vec2(sz)), ivec2(0), last);
    float l = CxSharpLuma(c.rgb);
    // The strongest luma step to a neighbour over the four axes, diagonals at 1/sqrt(2). Horizontal and
    // vertical peak deltas also drive stock's staircase-corner detector (aaMod).
    vec3 colorAa = vec3(0.0);
    float maxH = 0.0, maxV = 0.0;
    float best = 0.0;
    for (int i = 0; i < 4; i++)
    {
        ivec2 o = i == 0 ? ivec2(1, 0) : i == 1 ? ivec2(0, 1)
                : i == 2 ? ivec2(-1, 1) : ivec2(-1, -1);
        vec4 ca = texelFetch(uSrc, clamp(pix + o, ivec2(0), last), 0);
        vec4 cb = texelFetch(uSrc, clamp(pix - o, ivec2(0), last), 0);
        float a = CxSharpLuma(ca.rgb) - l;
        float b = CxSharpLuma(cb.rgb) - l;
        if (i == 0)
        {
            if (abs(a) < abs(b)) { colorAa = cb.rgb; maxH = b; }
            else { colorAa = ca.rgb; maxH = a; }
        }
        else if (i == 1)
        {
            if (abs(a) < abs(b)) { colorAa += cb.rgb; maxV = b; }
            else { colorAa += ca.rgb; maxV = a; }
        }
        if (c.a != ca.a) a = 0.0;
        if (c.a != cb.a) b = 0.0;
        best = max(best, (a > b ? a - abs(b) : b - abs(a)) * (i > 1 ? 0.707 : 1.0));
    }
    float aaMod = 0.0;
    if (maxH * maxV > 0.0)
    {
        float edgeMod = abs(maxH + maxV);
        aaMod = clamp(10.0 * edgeMod - 3.0, 0.0, CX_SH_AA_CAP);
        if (uSharpAa > 0.5)
            c.rgb = mix(c.rgb, colorAa * 0.5, aaMod);
    }
    float m = CX_SH_LIFT;
    float e = best - CX_SH_THRESH;
    if (e > 0.0 && e < CX_SH_RANGE)
    {
        float t = max(1.0 - e * (2.0 / CX_SH_RANGE), 0.0);
        m -= (1.0 - 2.0 * aaMod) * (1.0 - t * t);
    }
    float depthMod = CX_SH_DEPTH;
    if (uDepthLin.y > 0.0)
    {
        float rawD = max(textureLod(uDepth, vUV, 0.0).r, 0.0);
        float viewD = max(CxDepthViewZ(rawD, uDepthLin), 0.0);
        depthMod = 1.0 / (1.0 + viewD * CX_SH_DEPTH_FALLOFF);
    }
    // Divided by the fragment's own luminance, so the step is an absolute one rather than a proportion:
    // hue and saturation survive it. The 0.2 floor is the stock file's, against precision in the blacks.
    m /= max(CxSharpLuma(c.rgb), 0.2);
    c.rgb = clamp(c.rgb * (1.0 + depthMod * CX_SH_AMOUNT * m), 0.0, 1.0);
    return c;
}
