#ifndef CX_WX_SNOW
#define CX_WX_SNOW
// Snow ground-cover arithmetic: geometric vertical-plane rejection, relief-broken coverage edges, micro-shading
// and distance-filtered crystal sparkle. Pure functions of scalar inputs and CxWeatherHash (cx_wx_ring), with
// no sampler or uniform of its own so the snow-surface GPU golden compiles and runs them directly.

/// True geometric slope cosines (|faceNormal.z|) over which snow starts and reaches full pass: a vertical wall
/// or doorway plane (~0) takes zero snow even when its vertices carry an upward normal, while curved low-poly
/// hills stay smooth through the vertex normal above it.
const float CX_SNOW_GEO_MIN = 0.08;
const float CX_SNOW_GEO_MAX = 0.26;
/// Smoothing allowance between vertex normal and true face normal so faceted hills do not show triangle seams.
const float CX_SNOW_GEO_SLACK = 0.22;
/// Snow budget above which coverage reaches 1.0 even on raised surface relief, skipping edge micro-height taps.
const float CX_SNOW_EDGE_HI = 0.92;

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

/// Snow supply budget before relief masking: full open cover stays near 1 instead of turning muddy grey, while
/// <c>vary</c> carves gentle wind-scoured patches and <c>pile</c> banks deeper drifts against walls.
float CxSnowBudget(float amount, float open, float slope, float pile, float vary, float nBroad)
{
    float scoured = 1.0 - vary * smoothstep(0.48, 0.88, nBroad) * 0.28;
    return amount * open * slope * scoured * (1.0 + pile * 0.50);
}

/// x = softly feathered, relief-modulated coverage 0..1: linear across [0, 0.86] so shelter's smooth ramp
/// never collapses into a binary cutout, with windowed crevice-before-crest relief modulation that vanishes
/// at both 0 and 1; y = thickness 0..1 for mound relief prominence, normal smoothing and wall-drift lean.
vec2 CxSnowMask(float budget, float surfH, float nMed, float nFine)
{
    if (budget <= 0.001) return vec2(0.0);
    float relief = clamp(surfH * 0.55 + nMed * 0.30 + nFine * 0.15, 0.0, 1.0);
    float base = clamp(budget / 0.86, 0.0, 1.0);
    float win = 4.0 * base * (1.0 - base);
    float cov = clamp(base + (0.50 - relief) * 0.52 * win, 0.0, 1.0);
    float thick = smoothstep(0.10, 0.90, budget) * cov;
    return vec2(cov, thick);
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
