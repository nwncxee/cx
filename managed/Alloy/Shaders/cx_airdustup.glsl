// Lays cx_airdust_cs's air over the drawn world at full resolution:
//     hdr.rgb = hdr.rgb * keep + lit
// and writes mist coverage/in-scatter into the reactive mask so FSR/TAA history does not smear against mist.
// (lit, keep) comes off the four blocks nearest each pixel, each by its bilinear share and by how near the depth its
// ray was marched at lies to the pixel's own, so the air over a far wall does not haze a pillar in front of it.
#version 460 core

#include "cx_defblk.glsl"
#include "cx_reactive.glsl"

out vec4 frag;
layout(binding = 7) uniform sampler2D uGbDepth;
layout(binding = 8) uniform sampler2D uAirDust;

/// The side of the block of the main view one of cx_airdust_cs's rays stands for, pixels: AirScene.DustDiv, defined by
/// the build; an override built without it takes 4.
#ifndef CX_AIR_DIV
#define CX_AIR_DIV 4
#endif
/// Depth difference, as a share of the farther of two depths, past which a block has no say over a pixel.
const float CX_AIR_EDGE = 0.04;

/// The air at a pixel of depth z off the four blocks around it, t0..t3 (light, keep) marched at depths zq, a fraction f
/// across them: a block off the plane the pixel's depth slope g (per pixel) runs on has no say, so ground seen at a
/// slant blends where a pillar before a wall does not; where every block is off it, the nearest in depth stands.
vec4 CxAirUp(float z, vec4 zq, vec2 g, vec2 f, vec4 t0, vec4 t1, vec4 t2, vec4 t3)
{
    vec4 zp = z + float(CX_AIR_DIV) * (g.x * (vec4(0.0, 1.0, 0.0, 1.0) - f.x) + g.y * (vec4(0.0, 0.0, 1.0, 1.0) - f.y));
    vec4 rel = abs(zq - zp) / max(max(zq, zp), vec4(1e-6));
    vec4 w = vec4((1.0 - f.x) * (1.0 - f.y), f.x * (1.0 - f.y), (1.0 - f.x) * f.y, f.x * f.y) * max(1.0 - rel / CX_AIR_EDGE, 0.0);
    float sum = w.x + w.y + w.z + w.w;
    if (sum > 1e-4) return (w.x * t0 + w.y * t1 + w.z * t2 + w.w * t3) / sum;
    float m = min(min(rel.x, rel.y), min(rel.z, rel.w));
    return m == rel.x ? t0 : m == rel.y ? t1 : m == rel.z ? t2 : t3;
}

/// The depth's slope per pixel at p along axis a: the smaller one-sided step, so a pixel on an edge takes its own
/// surface's slope and not the jump to the other.
float CxAirUpSlope(ivec2 p, ivec2 a, float z)
{
    float up = texelFetch(uGbDepth, min(p + a, uRect.xy + uRect.zw - 1), 0).r - z;
    float down = z - texelFetch(uGbDepth, max(p - a, uRect.xy), 0).r;
    return abs(up) < abs(down) ? up : down;
}

/// The depth block q's ray was marched at: the depth under its middle pixel.
float CxAirUpDepth(ivec2 q)
{
    return texelFetch(uGbDepth, min(q * CX_AIR_DIV + CX_AIR_DIV / 2, uRect.zw - 1) + uRect.xy, 0).r;
}

/// Silhouette fallback when none of the 2x2 blocks lie on the pixel's depth plane: searches the 3x3 block
/// neighbourhood so a foreground edge or background mist sliver stays steady when sub-pixel jitter flips a
/// silhouette block's centre pixel across the jump. Falls back to the nearest block in depth if none match.
vec4 CxAirUp3x3(float z, vec2 g, vec2 u, ivec2 last)
{
    ivec2 c = clamp(ivec2(round(u)), ivec2(0), last);
    vec4 acc = vec4(0.0);
    float wSum = 0.0;
    float bestRel = 1e9;
    ivec2 bestQ = c;
    for (int dy = -1; dy <= 1; dy++)
        for (int dx = -1; dx <= 1; dx++)
        {
            ivec2 qb = clamp(c + ivec2(dx, dy), ivec2(0), last);
            float zb = CxAirUpDepth(qb);
            vec2 dxy = vec2(qb) - u;
            float zpb = z + float(CX_AIR_DIV) * (g.x * dxy.x + g.y * dxy.y);
            float relPlane = abs(zb - zpb) / max(max(zb, zpb), 1e-6);
            float relDirect = abs(zb - z) / max(max(zb, z), 1e-6);
            if (relDirect < bestRel) { bestRel = relDirect; bestQ = qb; }
            float rb = min(relPlane, relDirect);
            if (rb < CX_AIR_EDGE)
            {
                float w = (1.0 - rb / CX_AIR_EDGE) / (0.25 + dot(dxy, dxy));
                acc += w * texelFetch(uAirDust, qb, 0);
                wSum += w;
            }
        }
    return wSum > 1e-4 ? acc / wSum : texelFetch(uAirDust, bestQ, 0);
}

void main()
{
    fragReact = 0.0;
    ivec2 id = ivec2(gl_FragCoord.xy) - uRect.xy;
    if (any(lessThan(id, ivec2(0))) || any(greaterThanEqual(id, uRect.zw))) discard;
    ivec2 last = textureSize(uAirDust, 0) - 1;
    vec2 u = (vec2(id) - float(CX_AIR_DIV / 2)) / float(CX_AIR_DIV);
    ivec2 b = ivec2(floor(u));
    ivec2 q0 = clamp(b, ivec2(0), last), q1 = clamp(b + 1, ivec2(0), last);
    ivec2 q2 = ivec2(q1.x, q0.y), q3 = ivec2(q0.x, q1.y);
    vec4 t0 = texelFetch(uAirDust, q0, 0), t1 = texelFetch(uAirDust, q2, 0), t2 = texelFetch(uAirDust, q3, 0), t3 = texelFetch(uAirDust, q1, 0);
    ivec2 p = id + uRect.xy;
    float z = texelFetch(uGbDepth, p, 0).r;
    vec4 zq = vec4(CxAirUpDepth(q0), CxAirUpDepth(q2), CxAirUpDepth(q3), CxAirUpDepth(q1));
    if (min(min(t0.a, t1.a), min(t2.a, t3.a)) >= 1.0)
    {
        float minZq = min(min(zq.x, zq.y), min(zq.z, zq.w));
        if (z >= minZq * (1.0 - CX_AIR_EDGE)) discard;
    }
    vec2 g = vec2(CxAirUpSlope(p, ivec2(1, 0), z), CxAirUpSlope(p, ivec2(0, 1), z));
    vec2 f = u - vec2(b);
    vec4 zp = z + float(CX_AIR_DIV) * (g.x * (vec4(0.0, 1.0, 0.0, 1.0) - f.x) + g.y * (vec4(0.0, 0.0, 1.0, 1.0) - f.y));
    vec4 rel = abs(zq - zp) / max(max(zq, zp), vec4(1e-6));
    vec4 air = min(min(rel.x, rel.y), min(rel.z, rel.w)) < CX_AIR_EDGE
        ? CxAirUp(z, zq, g, f, t0, t1, t2, t3)
        : CxAirUp3x3(z, g, u, last);
    if (air.a >= 0.9995 && dot(air.rgb, air.rgb) <= 1e-8) discard;
    frag = air;
    float cov = clamp(1.0 - air.a, 0.0, 1.0);
    fragReact = CxReactiveAlpha(0.65 * smoothstep(0.10, 0.55, cov));
}
