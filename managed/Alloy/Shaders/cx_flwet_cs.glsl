// Persistent GPU ground-wetness clipmap solver (uFlGroundWet, RG16F: R = wetness [0..1], G = wetness * wetTopZ).
// Tracks surfaces soaked by live wave run-up, quay/bank overflow, and submerged beds, shifts cleanly
// with the interactive ripple clipmap (uFlOrigin / uFlShift), softens freshly soaked edges by one
// bounded texel, and dries linearly over 60 seconds once water recedes.
// Height G is stored premultiplied by wetness R so bilinear sampling in cx_wx_litsplice preserves the
// exact wetted elevation (topZ = G / R) at wet/dry boundaries without pulling heights toward 0.
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rg16f, binding = 0) uniform writeonly image2D uFlGroundWetOut;
uniform sampler2D uFlGroundWet; // previous frame ground wetness: (wet, wet * topZ)
uniform sampler2D uFlSim;       // live interactive ripple state: (h, vh, foam, energy)
uniform sampler2D uFlOceanC0;   // FFT Cascade 0: (Dx0, Dy0, Dz0, fold)
uniform sampler2D uFlOceanC1;   // FFT Cascade 1: (Dz1, Sx1, Sy1, Vz0)
uniform sampler2D uFlObstacle;  // 128 m obstacle map: dry=(solidZ,0,0,-1), wet=(localWaterZ,wallAng,openness,wallEdge>=0)
uniform sampler2D uFlHull;      // dry hulls of boats and ships: R > 0.5 inside

#include "cx_fluidblk.glsl"

const float CX_FLUID_GROUND_DRY_S = 60.0;

vec2 CxWetReadPrev(ivec2 coord, ivec2 shift, int gridN)
{
    ivec2 prev = coord + shift;
    if (prev.x < 0 || prev.y < 0 || prev.x >= gridN || prev.y >= gridN)
        return vec2(0.0);
    vec2 v = texelFetch(uFlGroundWet, prev, 0).rg;
    if (any(isnan(v)) || any(isinf(v)))
        return vec2(0.0);
    v.x = clamp(v.x, 0.0, 1.0);
    return v;
}

vec4 CxWetFetchObs(vec2 worldXY, float refWaterZ, out bool inBounds)
{
    vec2 obsUv = CxFluidObsUv(worldXY);
    inBounds = obsUv.x > 0.002 && obsUv.x < 0.998 && obsUv.y > 0.002 && obsUv.y < 0.998;
    if (!inBounds)
        return vec4(refWaterZ, 0.0, 0.0, -1.0);
    ivec2 otc = clamp(ivec2(floor(obsUv * CX_FL_OBS_RES)), ivec2(0), ivec2(511));
    vec4 o = texelFetch(uFlObstacle, otc, 0);
    if (any(isnan(o)) || any(isinf(o)))
        return vec4(refWaterZ, 0.0, 0.0, -1.0);
    return o;
}

/// Is this spot aboard a boat? Its floor may lie below the water beside it, so height says nothing there.
bool CxWetInHull(vec2 worldXY)
{
    return texelFetch(uFlHull, ivec2(CxFluidObsUv(worldXY) * CX_FL_HULL_RES), 0).r > 0.5;
}

float CxWetSampleOceanDz(vec2 worldXY, bool fftReady)
{
    if (!fftReady) return 0.0;
    float dz0 = textureLod(uFlOceanC0, worldXY / max(uFlOcean.x, 1.0), 0.0).z;
    float dz1 = textureLod(uFlOceanC1, worldXY / max(uFlOcean.y, 1.0), 0.0).x;
    if (isnan(dz0) || isinf(dz0)) dz0 = 0.0;
    if (isnan(dz1) || isinf(dz1)) dz1 = 0.0;
    return clamp(dz0 + dz1 * 0.5, -1.6, 1.6);
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    int gridN = max(int(uFlShift.z + 0.5), 16);
    if (tc.x >= gridN || tc.y >= gridN) return;

    if ((uFlCounts.z & 1) != 0)
    {
        imageStore(uFlGroundWetOut, tc, vec4(0.0));
        return;
    }

    ivec2 shift = ivec2(round(uFlShift.xy));
    float dt = clamp(uFlTime.x, 0.0, 0.10);
    float dx = max(uFlTime.z, 0.04);
    float invN = uFlShift.w;
    vec2 uv = (vec2(tc) + 0.5) * invN;
    vec2 worldXY = uFlOrigin.xy + uv * uFlOrigin.z;
    float refWaterZ = uFlOcean.w;

    bool fftReady = (uFlCounts.z & 4) != 0;
    bool obsReady = (uFlCounts.z & 8) != 0;

    vec2 prev = CxWetReadPrev(tc, shift, gridN);
    bool hadPrev = prev.x > 1e-4;
    float prevTopZ = hadPrev ? (prev.y / prev.x) : refWaterZ;

    // Linear 60-second drying on exposed ground once waves or splashes recede.
    float wet = max(prev.x - dt * (1.0 / CX_FLUID_GROUND_DRY_S), 0.0);
    float topZ = prevTopZ;

    if (!obsReady)
    {
        imageStore(uFlGroundWetOut, tc, vec4(wet, wet > 1e-4 ? wet * topZ : 0.0, 0.0, 0.0));
        return;
    }

    bool inBounds;
    vec4 obs = CxWetFetchObs(worldXY, refWaterZ, inBounds);
    if (!inBounds)
    {
        imageStore(uFlGroundWetOut, tc, vec4(wet, wet > 1e-4 ? wet * topZ : 0.0, 0.0, 0.0));
        return;
    }

    bool aboard = CxWetInHull(worldXY);
    if (aboard)
    {
        // what the sea soaked here before the boat came lies under it
        hadPrev = false;
        wet = 0.0;
    }
    if (obs.a >= -0.5 && !aboard)
    {
        // Wet texel (submerged bed, shore slope, or base of a quay wall / pillar right at the waterline).
        float localWaterZ = obs.r;
        float openness = clamp(obs.b, 0.0, 1.0);
        vec4 sim = texelFetch(uFlSim, tc, 0);
        float ripH = (any(isnan(sim)) || any(isinf(sim))) ? 0.0 : clamp(sim.r, -0.28, 0.28);
        float liveZ = localWaterZ + CxWetSampleOceanDz(worldXY, fftReady) * openness + ripH;
        float targetTopZ = liveZ + 0.12;

        // Submerged surfaces stay wet; high-water crests on sloped banks/walls slowly recede over ~60 s.
        wet = 1.0;
        if (!hadPrev)
            topZ = targetTopZ;
        else if (targetTopZ >= topZ)
            topZ = targetTopZ;
        else
            topZ = max(targetTopZ, topZ - dt * 0.015);
    }
    else
    {
        // Dry texel (stone quay, riverbank, sandy beach, ship deck): soak from adjacent wave run-up or overflow.
        float solidZ = obs.r;
        float r1 = max(dx * 2.2, 0.35);
        float r2 = max(dx * 4.5, 0.80);
        const vec2 dirs[8] = vec2[8](
            vec2( 1.0,  0.0), vec2(-1.0,  0.0), vec2( 0.0,  1.0), vec2( 0.0, -1.0),
            vec2( 0.70710678,  0.70710678), vec2(-0.70710678,  0.70710678),
            vec2( 0.70710678, -0.70710678), vec2(-0.70710678, -0.70710678)
        );

        float soak = 0.0;
        float bestCrestZ = solidZ;
        float baseDz = CxWetSampleOceanDz(worldXY, fftReady);

        for (int i = 0; i < 8 && !aboard; i++)
        {
            float rad = i < 4 ? r1 : r2;
            vec2 nbWorld = worldXY + dirs[i] * rad;
            bool nbOk;
            vec4 nbObs = CxWetFetchObs(nbWorld, refWaterZ, nbOk);
            if (!nbOk || nbObs.a < -0.5) continue;

            float nbWaterZ = nbObs.r;
            float nbOpen = clamp(nbObs.b, 0.0, 1.0);
            vec2 nbUv = CxFluidUv(nbWorld);
            float nbRipH = 0.0;
            float nbFoam = 0.0;
            if (nbUv.x > 0.002 && nbUv.x < 0.998 && nbUv.y > 0.002 && nbUv.y < 0.998)
            {
                vec4 nbSim = textureLod(uFlSim, nbUv, 0.0);
                if (!any(isnan(nbSim)) && !any(isinf(nbSim)))
                {
                    nbRipH = clamp(nbSim.r, -0.28, 0.28);
                    nbFoam = clamp(nbSim.b, 0.0, 1.0);
                }
            }

            float crestZ = nbWaterZ + baseDz * nbOpen + nbRipH;
            float over = crestZ - solidZ;
            float s;
            if (i < 4)
            {
                // Immediate shoreline / quay lip: run-up and capillary wash whenever waves approach or overtop.
                s = smoothstep(-0.11, 0.04, over);
                if (nbFoam > 0.24 && solidZ <= nbWaterZ + 0.48)
                {
                    float sprayH = 1.0 - smoothstep(0.05, 0.48, solidZ - nbWaterZ);
                    s = max(s, smoothstep(0.24, 0.72, nbFoam) * sprayH * 0.85);
                }
            }
            else
            {
                // Further inland: soak only when a wave crest genuinely overtops solidZ or crashes heavily onto a low quay.
                s = smoothstep(0.00, 0.15, over);
                if (nbFoam > 0.40 && solidZ <= nbWaterZ + 0.30)
                {
                    float sprayH = 1.0 - smoothstep(0.0, 0.30, solidZ - nbWaterZ);
                    s = max(s, smoothstep(0.40, 0.85, nbFoam) * sprayH * 0.72);
                }
            }

            if (s > soak)
            {
                soak = s;
                bestCrestZ = crestZ;
            }
        }

        // Waterfall spray-zone rock soaking: damp plunge boulders and lower gorge rocks around active falls
        // (strictly below the crest elevation so upper dry cliff rims & grass never get soaked).
        int fallCount = clamp(uFlFallCtrl.x, 0, CX_FLUID_MAX_WATERFALLS);
        if (fallCount > 0)
        {
            vec2 windShift = uFlWind.xy * (clamp(uFlWind.z, 0.0, 4.0) * 0.25);
            for (int f = 0; f < fallCount; f++)
            {
                vec4 seg = uFlFallSeg[f];
                vec4 meta = uFlFallMeta[f];
                float topZ = meta.x;
                float botZ = meta.y;
                if (solidZ < botZ - 0.50 || solidZ > topZ + 0.12) continue;
                vec2 outDir = dot(meta.zw, meta.zw) > 1e-4 ? normalize(meta.zw) : vec2(0.0, 1.0);
                vec2 shift = outDir * 0.55 + windShift;
                // Trim 15% from each segment endpoint so buried tile wings inside canyon walls do not soak dry banks.
                vec2 sA = mix(seg.xy, seg.zw, 0.15) + shift;
                vec2 sB = mix(seg.xy, seg.zw, 0.85) + shift;
                float segT;
                vec2 closest = CxFlClosestOnSeg(worldXY, sA, sB, segT);
                float dist = length(worldXY - closest);
                float drop = max(topZ - botZ, 0.45);
                float rad = clamp(1.5 + drop * 0.16, 1.5, 2.8);
                if (dist >= rad) continue;
                float radial = 1.0 - dist / rad;
                float zNorm = clamp((solidZ - botZ) / max(drop, 0.45), 0.0, 1.0);
                float fallSoak = clamp(radial * radial * mix(0.82, 0.22, zNorm), 0.0, 0.85);
                if (fallSoak > soak)
                {
                    soak = fallSoak;
                    bestCrestZ = max(bestCrestZ, solidZ + 0.12);
                }
            }
        }

        if (soak > 0.01)
        {
            wet = max(wet, soak);
            float newTopZ = max(solidZ + 0.14, bestCrestZ + 0.12);
            topZ = hadPrev ? max(topZ, newTopZ) : newTopZ;
        }

        // Strictly 1-texel bounded organic softening along freshly soaked dry edges (max 0.55 < 0.78 threshold,
        // so wetness softens ragged grid steps without ever creeping across dry ground).
        float wick = 0.0;
        const ivec2 card[4] = ivec2[4](ivec2(1, 0), ivec2(-1, 0), ivec2(0, 1), ivec2(0, -1));
        for (int i = 0; i < 4 && !aboard; i++)
        {
            vec2 nbW = CxWetReadPrev(tc + card[i], shift, gridN);
            if (nbW.x > 0.78)
            {
                float nbTop = nbW.y / nbW.x;
                if (abs(nbTop - (solidZ + 0.14)) < 0.42)
                    wick = max(wick, (nbW.x - 0.78) * (0.55 / 0.22));
            }
        }
        if (wick > wet)
        {
            wet = wick;
            float newTopZ = solidZ + 0.14;
            topZ = hadPrev ? max(topZ, newTopZ) : newTopZ;
        }
    }

    imageStore(uFlGroundWetOut, tc, vec4(wet, wet > 1e-4 ? wet * topZ : 0.0, 0.0, 0.0));
}
