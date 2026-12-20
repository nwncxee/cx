// GPU wave-height & slope probe compute pass for swimming creatures and floating placeables.
// Evaluates a 5-point footprint average matching cx_flwater_vs.glsl (FFT dual-cascade ocean
// gated by wet-only obstacle openness + river mode, plus local interactive ripple height).
#version 460 core
layout(local_size_x = 64, local_size_y = 1, local_size_z = 1) in;

uniform sampler2D uFlOceanC0;   // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlOceanC1;   // FFT Cascade 1: (Dz1, Sx1, Sy1, Vz0)
uniform sampler2D uFlSim;       // Local interactive ripple/wake clipmap: (h, vh, foam, energy)
uniform sampler2D uFlObstacle;  // Top-down obstacle & fetch map: wet=(localWaterZ, wallAng, openness, wallEdge)

#include "cx_fluidblk.glsl"

layout(std430, binding = 12) readonly buffer CxFluidBobIn
{
    vec4 uFlBobReq[]; // xy = worldXY, z = footprint radius (m), w = 1 + (flowMode & 7) + (hasAuthFlow ? 8 : 0); 0 = skip
};

layout(std430, binding = 13) writeonly buffer CxFluidBobOut
{
    vec4 uFlBobRes[]; // x = dispZ (m), y = slopeX, z = slopeY, w = openness
};

/// Wet-only bilinear basin openness matching cx_flwater_vs.glsl (returns 1.0 outside obstacle bounds).
/// When the probe sits inside a dry hull footprint (e.g. a static boat rasterized into uFlObstacle),
/// marches 8 symmetric compass rays outward up to searchRadiusM + 1 m to sample the nearest wet collar's
/// basin openness and interactive ripple height (preventing static hulls from self-occluding buoyancy).
void CxFlBobSampleObs(vec2 worldXY, float searchRadiusM, out float outOpen, out bool outDry, out float outCollarRip)
{
    outOpen = 1.0;
    outDry = false;
    outCollarRip = 0.0;
    if ((uFlCounts.z & 8) == 0) return;

    vec2 uv = CxFluidObsUv(worldXY);
    float mask = CxFluidObsMask(uv);
    if (mask <= 1e-4) return;

    vec2 fc = clamp(uv * CX_FL_OBS_RES - 0.5, vec2(0.0), vec2(CX_FL_OBS_RES - 1.001));
    ivec2 c0 = ivec2(floor(fc));
    vec2 f = fract(fc);
    vec4 s00 = texelFetch(uFlObstacle, c0, 0);
    vec4 s10 = texelFetch(uFlObstacle, c0 + ivec2(1, 0), 0);
    vec4 s01 = texelFetch(uFlObstacle, c0 + ivec2(0, 1), 0);
    vec4 s11 = texelFetch(uFlObstacle, c0 + ivec2(1, 1), 0);

    float w00 = (s00.a >= -0.5) ? (1.0 - f.x) * (1.0 - f.y) : 0.0;
    float w10 = (s10.a >= -0.5) ? f.x * (1.0 - f.y) : 0.0;
    float w01 = (s01.a >= -0.5) ? (1.0 - f.x) * f.y : 0.0;
    float w11 = (s11.a >= -0.5) ? f.x * f.y : 0.0;
    float wSum = w00 + w10 + w01 + w11;
    if (wSum > 1e-4)
    {
        float open = (s00.b * w00 + s10.b * w10 + s01.b * w01 + s11.b * w11) / wSum;
        if (isnan(open) || isinf(open)) return;
        outOpen = mix(1.0, clamp(open, 0.0, 1.0), mask);
        return;
    }

    outDry = true;
    float mPerTex = max(uFlObsBounds.z, 1.0) / CX_FL_OBS_RES;
    float searchM = clamp(searchRadiusM + 1.0, 1.0, 14.0);
    int maxTex = clamp(int(ceil(searchM / mPerTex)), 4, 64);
    vec2 tcF = uv * CX_FL_OBS_RES;

    const vec2 dirs[8] = vec2[8](
        vec2( 1.0,  0.0), vec2(-1.0,  0.0), vec2( 0.0,  1.0), vec2( 0.0, -1.0),
        vec2( 0.70710678,  0.70710678), vec2(-0.70710678,  0.70710678),
        vec2( 0.70710678, -0.70710678), vec2(-0.70710678, -0.70710678)
    );

    float openSum = 0.0;
    float ripSum = 0.0;
    float hitWSum = 0.0;
    for (int d = 0; d < 8; d++)
    {
        vec2 dir = dirs[d];
        int stepTex = 1;
        for (int iter = 0; iter < 36; iter++)
        {
            if (stepTex > maxTex) break;
            ivec2 ptc = ivec2(floor(tcF + dir * float(stepTex)));
            if (ptc.x < 0 || ptc.x >= 512 || ptc.y < 0 || ptc.y >= 512) break;
            vec4 s = texelFetch(uFlObstacle, ptc, 0);
            if (s.a >= -0.5)
            {
                float open = (!isnan(s.b) && !isinf(s.b)) ? clamp(s.b, 0.0, 1.0) : 0.0;
                vec2 hitXY = uFlObsBounds.xy + (vec2(ptc) + 0.5) * mPerTex;
                float ripEdge;
                vec4 rip = CxFluidRead(uFlSim, hitXY, ripEdge);
                float hRip = (any(isnan(rip)) || any(isinf(rip))) ? 0.0 : rip.r;
                float w = 1.0 / (float(stepTex) + 1.0);
                openSum += open * w;
                ripSum += hRip * w;
                hitWSum += w;
                break;
            }
            stepTex += (stepTex < 4) ? 1 : 2;
        }
    }

    if (hitWSum > 1e-4)
    {
        outOpen = mix(1.0, clamp(openSum / hitWSum, 0.0, 1.0), mask);
        outCollarRip = ripSum / hitWSum;
    }
    else
    {
        outOpen = 0.0;
        outCollarRip = 0.0;
    }
}

float CxFlBobSampleH(vec2 worldXY, int flMode, bool hasAuthFlow, float searchRadiusM, out float outOpen)
{
    bool isWaterfall = flMode == 4;
    float obsOpen = 1.0;
    bool isDry = false;
    float collarRip = 0.0;
    if ((uFlCounts.z & 8) != 0)
        CxFlBobSampleObs(worldXY, searchRadiusM, obsOpen, isDry, collarRip);

    float openness = flMode == 3 ? 1.0
                   : (flMode == 1 || flMode == 2 || isWaterfall) ? 0.0
                   : obsOpen;
    outOpen = openness;
    float riverW = flMode == 2 ? 1.0
                 : (flMode == 0 && hasAuthFlow) ? (1.0 - smoothstep(0.18, 0.58, openness))
                 : 0.0;
    float oceanAmp = (flMode == 1 || flMode == 2 || isWaterfall) ? 0.0 : openness * (1.0 - riverW);

    float camDist = length(worldXY - CxFluidSmoothCenter());
    float distFade = 1.0 - smoothstep(45.0, 95.0, camDist);

    float hOcean = 0.0;
    if ((uFlCounts.z & 4) != 0 && oceanAmp > 1e-4)
    {
        vec4 c0 = textureLod(uFlOceanC0, worldXY / max(uFlOcean.x, 1.0), 0.0);
        vec4 c1 = textureLod(uFlOceanC1, worldXY / max(uFlOcean.y, 1.0), 0.0);
        if (any(isnan(c0)) || any(isinf(c0))) c0 = vec4(0.0);
        if (any(isnan(c1)) || any(isinf(c1))) c1 = vec4(0.0);
        hOcean = (c0.z + c1.x * 0.45) * oceanAmp;
    }

    float hRip;
    if (isDry)
    {
        hRip = collarRip;
    }
    else
    {
        float ripEdge;
        vec4 rip = CxFluidRead(uFlSim, worldXY, ripEdge);
        hRip = (any(isnan(rip)) || any(isinf(rip))) ? 0.0 : rip.r;
    }
    return (hOcean + hRip) * distFade;
}

void main()
{
    uint idx = gl_GlobalInvocationID.x;
    if (idx >= 128u) return;

    vec4 req = uFlBobReq[idx];
    int code = int(req.w + 0.5);
    if (code <= 0)
    {
        uFlBobRes[idx] = vec4(0.0);
        return;
    }

    int flMode = (code - 1) & 7;
    bool hasAuthFlow = ((code - 1) & 8) != 0;
    float s = clamp(req.z * 0.65, 0.25, 2.2);

    float openC, openTmp;
    float hC  = CxFlBobSampleH(req.xy, flMode, hasAuthFlow, req.z, openC);
    float hPx = CxFlBobSampleH(req.xy + vec2(s, 0.0), flMode, hasAuthFlow, req.z, openTmp);
    float hNx = CxFlBobSampleH(req.xy - vec2(s, 0.0), flMode, hasAuthFlow, req.z, openTmp);
    float hPy = CxFlBobSampleH(req.xy + vec2(0.0, s), flMode, hasAuthFlow, req.z, openTmp);
    float hNy = CxFlBobSampleH(req.xy - vec2(0.0, s), flMode, hasAuthFlow, req.z, openTmp);

    float dispZ = (hC * 2.0 + hPx + hNx + hPy + hNy) * (1.0 / 6.0);
    float inv2s = 0.5 / s;
    float slopeX = (hPx - hNx) * inv2s;
    float slopeY = (hPy - hNy) * inv2s;

    vec4 res = vec4(dispZ, slopeX, slopeY, openC);
    if (any(isnan(res)) || any(isinf(res))) res = vec4(0.0);
    uFlBobRes[idx] = res;
}
