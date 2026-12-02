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
    if (min(min(t0.a, t1.a), min(t2.a, t3.a)) >= 1.0) discard;
    ivec2 p = id + uRect.xy;
    float z = texelFetch(uGbDepth, p, 0).r;
    vec4 zq = vec4(CxAirUpDepth(q0), CxAirUpDepth(q2), CxAirUpDepth(q3), CxAirUpDepth(q1));
    vec2 g = vec2(CxAirUpSlope(p, ivec2(1, 0), z), CxAirUpSlope(p, ivec2(0, 1), z));
    vec4 air = CxAirUp(z, zq, g, u - vec2(b), t0, t1, t2, t3);
    if (air.a >= 0.9995 && dot(air.rgb, air.rgb) <= 1e-8) discard;
    frag = air;
    float share = max(1.0 - air.a, max(max(air.r, air.g), air.b));
    fragReact = CxReactiveAlpha(share);
}
