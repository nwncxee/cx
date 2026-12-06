// Lays cx_airdust_cs's air over the drawn world at full resolution:
//     hdr.rgb = hdr.rgb * keep + lit
// Intentionally leaves the FSR/TAA reactive mask untouched (like volumetric fog in cx_skyfog_f.glsl) so temporal
// history stays in charge of sub-pixel geometry such as grass blades underneath mist.
// (lit, keep) comes off the four blocks nearest each pixel, each by its bilinear share and by how near the depth its
// ray was marched at lies to the pixel's own, so the air over a far wall does not haze a pillar in front of it.
#version 460 core

#include "cx_defblk.glsl"

out vec4 frag;
layout(binding = 7) uniform sampler2D uGbDepth;
layout(binding = 8) uniform sampler2D uAirDust;
layout(binding = 9) uniform sampler2D uAirDepth;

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

/// The depth's slope per pixel at p along axis a: the smaller one-sided step when both sides agree in sign, or zero at
/// a thin spike/valley (e.g. a 1-px grass blade) so a blade does not extrapolate a steep fake plane over neighbours.
float CxAirUpSlope(ivec2 p, ivec2 a, float z)
{
    float up = texelFetch(uGbDepth, min(p + a, uRect.xy + uRect.zw - 1), 0).r - z;
    float down = z - texelFetch(uGbDepth, max(p - a, uRect.xy), 0).r;
    if (up * down <= 0.0) return 0.0;
    return abs(up) < abs(down) ? up : down;
}

/// Block q's marched depth and winning inner-2x2 pixel coordinate, read from uAirDepth in a single tap.
float CxAirUpBlock(ivec2 q, out vec2 pos)
{
    vec2 bd = texelFetch(uAirDepth, q, 0).rg;
    int c = int(bd.y + 0.5);
    ivec2 lo = uRect.xy;
    ivec2 hi = uRect.xy + uRect.zw - 1;
    ivec2 off = ivec2((c & 1) - 1, (c >> 1) - 1);
    pos = vec2(clamp(q * CX_AIR_DIV + CX_AIR_DIV / 2 + off + lo, lo, hi));
    return bd.x;
}

/// Silhouette fallback when none of the 2x2 blocks lie on the pixel's depth plane: searches the 3x3 block
/// neighbourhood so a foreground edge or background mist sliver stays steady when sub-pixel jitter flips a
/// block's pixel across a depth jump. When every surrounding block sits moderately past a thin feature (such as a
/// grass blade or chain above/before mist), smoothly weights the neighbourhood by depth proximity instead of snapping to one.
vec4 CxAirUp3x3(float z, vec2 g, vec2 u, ivec2 p, ivec2 last)
{
    ivec2 c = clamp(ivec2(round(u)), ivec2(0), last);
    vec4 acc = vec4(0.0);
    float wSum = 0.0;
    vec4 softAcc = vec4(0.0);
    float softW = 0.0;
    float bestRel = 1e9;
    ivec2 bestQ = c;
    for (int dy = -1; dy <= 1; dy++)
        for (int dx = -1; dx <= 1; dx++)
        {
            ivec2 qb = clamp(c + ivec2(dx, dy), ivec2(0), last);
            vec2 pos;
            float zb = CxAirUpBlock(qb, pos);
            vec2 dp = pos - vec2(p);
            float zpb = z + g.x * dp.x + g.y * dp.y;
            float relPlane = abs(zb - zpb) / max(max(zb, zpb), 1e-6);
            float relDirect = abs(zb - z) / max(max(zb, z), 1e-6);
            if (relDirect < bestRel) { bestRel = relDirect; bestQ = qb; }
            float rb = min(relPlane, relDirect);
            vec2 dxy = dp / float(CX_AIR_DIV);
            float invDist = 1.0 / (0.25 + dot(dxy, dxy));
            vec4 sampleAir = texelFetch(uAirDust, qb, 0);
            if (rb < CX_AIR_EDGE)
            {
                float w = (1.0 - rb / CX_AIR_EDGE) * invDist;
                acc += w * sampleAir;
                wSum += w;
            }
            else if (wSum <= 1e-4)
            {
                float sw = exp(-rb * 40.0) * invDist;
                softAcc += sw * sampleAir;
                softW += sw;
            }
        }
    if (wSum > 1e-4) return acc / wSum;
    return softW > 1e-12 ? softAcc / softW : texelFetch(uAirDust, bestQ, 0);
}

void main()
{
    ivec2 id = ivec2(gl_FragCoord.xy) - uRect.xy;
    if (any(lessThan(id, ivec2(0))) || any(greaterThanEqual(id, uRect.zw))) discard;
    ivec2 last = textureSize(uAirDust, 0) - 1;
    float halfBlock = float(CX_AIR_DIV) * 0.5 - 0.5;
    vec2 u = (vec2(id) - halfBlock) / float(CX_AIR_DIV);
    ivec2 b = ivec2(floor(u));
    ivec2 q0 = clamp(b, ivec2(0), last), q1 = clamp(b + 1, ivec2(0), last);
    ivec2 q2 = ivec2(q1.x, q0.y), q3 = ivec2(q0.x, q1.y);
    vec4 t0 = texelFetch(uAirDust, q0, 0), t1 = texelFetch(uAirDust, q2, 0), t2 = texelFetch(uAirDust, q3, 0), t3 = texelFetch(uAirDust, q1, 0);
    ivec2 p = id + uRect.xy;
    float z = texelFetch(uGbDepth, p, 0).r;
    vec2 pos0, pos1, pos2, pos3;
    vec4 zq = vec4(CxAirUpBlock(q0, pos0), CxAirUpBlock(q2, pos1), CxAirUpBlock(q3, pos2), CxAirUpBlock(q1, pos3));
    if (min(min(t0.a, t1.a), min(t2.a, t3.a)) >= 1.0)
    {
        float minZq = min(min(zq.x, zq.y), min(zq.z, zq.w));
        if (z >= minZq * (1.0 - CX_AIR_EDGE)) discard;
    }
    vec2 f = u - vec2(b);
    vec4 tMin = min(min(t0, t1), min(t2, t3));
    vec4 tMax = max(max(t0, t1), max(t2, t3));
    vec4 tDiff = tMax - tMin;
    vec4 relDirect = abs(zq - z) / max(max(zq, vec4(z)), vec4(1e-6));
    if (max(max(tDiff.x, tDiff.y), max(tDiff.z, tDiff.w)) <= 0.002
        && max(max(relDirect.x, relDirect.y), max(relDirect.z, relDirect.w)) < CX_AIR_EDGE)
    {
        vec4 air = mix(mix(t0, t1, f.x), mix(t2, t3, f.x), f.y);
        if (air.a >= 0.9995 && dot(air.rgb, air.rgb) <= 1e-8) discard;
        frag = air;
        return;
    }
    vec2 g = vec2(CxAirUpSlope(p, ivec2(1, 0), z), CxAirUpSlope(p, ivec2(0, 1), z));
    vec2 grid0 = vec2(b) * float(CX_AIR_DIV) + halfBlock + vec2(uRect.xy);
    vec2 grid1 = vec2(b + ivec2(1, 0)) * float(CX_AIR_DIV) + halfBlock + vec2(uRect.xy);
    vec2 grid2 = vec2(b + ivec2(0, 1)) * float(CX_AIR_DIV) + halfBlock + vec2(uRect.xy);
    vec2 grid3 = vec2(b + ivec2(1, 1)) * float(CX_AIR_DIV) + halfBlock + vec2(uRect.xy);
    vec4 zqAdj = vec4(
        zq.x > 0.0 ? max(zq.x - dot(g, pos0 - grid0), 0.0) : 0.0,
        zq.y > 0.0 ? max(zq.y - dot(g, pos1 - grid1), 0.0) : 0.0,
        zq.z > 0.0 ? max(zq.z - dot(g, pos2 - grid2), 0.0) : 0.0,
        zq.w > 0.0 ? max(zq.w - dot(g, pos3 - grid3), 0.0) : 0.0);
    vec4 zp = z + float(CX_AIR_DIV) * (g.x * (vec4(0.0, 1.0, 0.0, 1.0) - f.x) + g.y * (vec4(0.0, 0.0, 1.0, 1.0) - f.y));
    vec4 rel = abs(zqAdj - zp) / max(max(zqAdj, zp), vec4(1e-6));
    vec4 air = min(min(rel.x, rel.y), min(rel.z, rel.w)) < CX_AIR_EDGE
        ? CxAirUp(z, zqAdj, g, f, t0, t1, t2, t3)
        : CxAirUp3x3(z, g, u, p, last);
    if (air.a >= 0.9995 && dot(air.rgb, air.rgb) <= 1e-8) discard;
    frag = air;
}
