#ifndef CX_WX_SNOW
#define CX_WX_SNOW
// Snow ground-cover arithmetic: geometric vertical-plane rejection, the cover's lumpy edge, packed roads, micro-shading
// and distance-filtered crystal sparkle. Pure functions of scalar inputs, cx_wx_snowlay and CxWeatherHash (cx_wx_ring),
// with no sampler or uniform of its own so the snow-surface GPU golden compiles and runs them directly.
#include "cx_wx_snowlay.glsl"

/// True geometric slope cosines (|faceNormal.z|) over which snow starts and reaches full pass: a vertical wall
/// or doorway plane (~0) takes zero snow even when its vertices carry an upward normal, while curved low-poly
/// hills stay smooth through the vertex normal above it.
const float CX_SNOW_GEO_MIN = 0.08;
const float CX_SNOW_GEO_MAX = 0.26;
/// Smoothing allowance between vertex normal and true face normal so faceted hills do not show triangle seams.
const float CX_SNOW_GEO_SLACK = 0.22;

/// True when slope alone zeroes out snow before any texture fetches run. Matches <c>CxSnowSlope</c> conservatively.
bool CxSnowSlopeZero(float up, float geoUp, float cosSlope)
{
    return geoUp <= min(CX_SNOW_GEO_MIN, cosSlope * 0.5)
        || min(up, geoUp + CX_SNOW_GEO_SLACK) <= cosSlope - 0.28;
}

/// Slope share 0..1 from interpolated vertex <c>up</c>, geometric face cosine <c>geoUp</c>, slope cutoff and noise.
float CxSnowSlope(float up, float geoUp, float cosSlope, float nMed)
{
    float geoGate = smoothstep(min(CX_SNOW_GEO_MIN, cosSlope * 0.5),
                               min(CX_SNOW_GEO_MAX, max(cosSlope, 0.10)), geoUp);
    float effUp = min(up, geoUp + CX_SNOW_GEO_SLACK);
    return smoothstep(cosSlope - 0.14, cosSlope + 0.14, effUp + (nMed - 0.5) * 0.28) * geoGate;
}

/// How much of a surface's own relief (0 deep in it .. 1 on its crests) and of the fine noise shows in the edge of the cover.
float CxSnowRough(float surfH, float nFine) { return (surfH - 0.5) * 0.25 + (nFine - 0.5) * 0.2; }

/// Snow cover 0..1 from `margin`, the supply past what the point needs. With `whole` at 1 it comes and goes a lump at a
/// time, each where its own random number `lump` says; at 0 it is one soft ramp, for pixels too large to hold a lump.
float CxSnowCover(float margin, float lump, float whole)
{
    float w = mix(0.5, 0.07, whole);
    float at = w + lump * (1.0 - 2.0 * w);
    return smoothstep(at - w, at + w, clamp(margin / CX_SNOW_EDGE, 0.0, 1.0));
}

/// How much lumps show at a pixel `px` metres wide, `dist` metres off: gone before they are too small to hold still.
float CxSnowLumpNear(float px, float dist)
{
    return (1.0 - smoothstep(0.018, 0.042, px)) * (1.0 - smoothstep(20.0, 32.0, dist));
}

/// The side the snow ends in, where its depth falls by `slope` metres a metre: seen through more snow, it is bluer and darker.
vec3 CxSnowSideTint(float slope) { return mix(vec3(1.0), vec3(0.80, 0.87, 0.96), smoothstep(0.15, 0.9, slope)); }

/// A slope as steep as `g` while it is gentle, and never steeper than `most`: it bends over on the way, where a cut would leave a
/// crease for the light to draw.
vec2 CxSnowSoft(vec2 g, float most) { return g / sqrt(1.0 + dot(g, g) / (most * most)); }

/// How broken a footprint leaves the snow, 0..1: the crumbs round it, a little of its walls, and nothing of its packed floor.
float CxSnowPrintLumps(float print, float rim)
{
    return max(0.35 * smoothstep(0.05, 0.3, print) * (1.0 - smoothstep(0.5, 0.9, print)), 0.8 * smoothstep(0.05, 0.6, rim));
}

/// How disturbed the snow is, 0..1: what trod on it, or lying too thin to close. Untouched snow of any depth is 0.
float CxSnowBroken(float margin, float trodden) { return max(trodden, 1.0 - clamp(margin / CX_SNOW_FRINGE, 0.0, 1.0)); }

/// Share of the surface that snow packed down on a road hides, 1 off it. `wear` 0..1 is how worn through it is there.
float CxSnowPackedHides(float amount, float packed, float wear)
{
    return 1.0 - packed * mix(0.62, 0.16, amount * amount) * mix(0.55, 1.25, wear);
}

/// The colour of snow packed down on a road as a share of loose snow's: grey-blue, whitening as the cover nears full.
vec3 CxSnowPackedTint(float amount, float packed)
{
    return mix(vec3(1.0), mix(vec3(0.50, 0.58, 0.69), vec3(0.74, 0.80, 0.89), amount), packed);
}

/// Alpine cool-trough / warm-ivory-crest tint and drift brightening so snow mounds read with sculptural depth.
vec3 CxSnowTint(float snowAlbedo, float height, float pile)
{
    float h = clamp(height, 0.0, 1.0);
    vec3 tint = mix(vec3(0.86, 0.92, 1.01), vec3(1.04, 1.02, 0.99), h);
    return vec3(snowAlbedo) * tint * (1.0 + clamp(pile, 0.0, 1.0) * 0.09);
}

/// Jittered circular micro-facet pinpoint crystal glint faded by pixel footprint <c>px</c> so sunlit snow sparkles
/// cleanly without square cell grid artifacts or ambient shadow dust.
float CxSnowSparkle(vec3 worldPos, vec3 N, vec3 V, vec3 lightDir, float px)
{
    float fade = 1.0 - smoothstep(0.006, 0.024, px);
    if (fade <= 0.0) return 0.0;
    vec3 q = worldPos * 85.0;
    vec3 cell = floor(q);
    vec2 f = q.xy - cell.xy;
    vec2 p = cell.xy + cell.z * vec2(0.37, 0.71);
    vec2 center = vec2(0.22) + 0.56 * vec2(CxWeatherHash(p + 11.1), CxWeatherHash(p + 29.7));
    float dotMask = smoothstep(0.30, 0.04, length(f - center));
    if (dotMask <= 0.0) return 0.0;
    float a = CxWeatherHash(p) * 6.2831853;
    float r = 0.25 + 0.75 * CxWeatherHash(p + 17.3);
    vec3 facet = normalize(N + vec3(cos(a) * r, sin(a) * r, 0.0));
    vec3 hs = V + lightDir;
    vec3 H = dot(hs, hs) > 1e-6 ? normalize(hs) : N;
    float d = max(dot(facet, H), 0.0);
    float glint = pow(d, 140.0);
    float crystal = smoothstep(0.68, 1.0, CxWeatherHash(p + 43.7));
    return glint * crystal * dotMask * fade;
}
#endif
