// Top-down solid obstacle, water-presence, water-depth, and basin fetch/openness baker (512x512 RGBA16F over 128 m).
// Reconstructs solidTopZ from uFlSolidDep and authored water presence/elevation from uFlWaterDep.
// Output encoding (unambiguous across multi-elevation areas, zero extra textures):
//   Dry / void texels (!hasWater): R = solidTopZ (m), G = 0, B = 0, A = -1.0 (explicit dry sentinel).
//   Wet water texels (hasWater):   R = localWaterZ (m),
//                                  G = wallAngleEncoded (> 0.5 => wallN = vec2(cos(G-4), sin(G-4)), 0 => no wall),
//                                  B = openness [0..1] (basin width, wind fetch & vertical depth: ~0 in fountains/creeks, 1 in deep harbors/seas),
//                                  A = wallEdge [0..1] (smooth isotropic circular Euclidean distance to nearest solid).
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform writeonly image2D uFlObsOut;
uniform sampler2D uFlSolidDep; // 512x512 D32F nearest; reversed ortho: d=1 at refWaterZ+10, d=0 at refWaterZ-6
uniform sampler2D uFlWaterDep; // 512x512 D32F nearest; reversed ortho of non-hosted AlloyClass.Water meshes

#include "cx_fluidblk.glsl"

float CxObsDepthZ(sampler2D dep, ivec2 tc, float zBot, float zTop, out float rawD)
{
    rawD = texelFetch(dep, clamp(tc, ivec2(0), ivec2(511)), 0).r;
    if (isnan(rawD) || isinf(rawD)) { rawD = 0.0; return zBot; }
    rawD = clamp(rawD, 0.0, 1.0);
    return mix(zBot, zTop, rawD);
}

bool CxObsTexelWetDepth(ivec2 tc, float zBot, float zTop, out float depthM)
{
    float sD, wD;
    float sZ = CxObsDepthZ(uFlSolidDep, tc, zBot, zTop, sD);
    float wZ = CxObsDepthZ(uFlWaterDep, tc, zBot, zTop, wD);
    bool wet = (wD > 1e-4) && (sZ < wZ - 0.04);
    depthM = wet ? ((sD > 1e-4) ? max(wZ - sZ, 0.0) : CX_FL_OBS_Z_BELOW) : 0.0;
    return wet;
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= 512 || tc.y >= 512) return;

    float refZ = uFlOcean.w;
    float zBot = refZ - CX_FL_OBS_Z_BELOW;
    float zTop = refZ + CX_FL_OBS_Z_ABOVE;

    float solidD, waterD;
    float solidZ = CxObsDepthZ(uFlSolidDep, tc, zBot, zTop, solidD);
    float waterZ = CxObsDepthZ(uFlWaterDep, tc, zBot, zTop, waterD);

    // True open water ONLY where an authored NWN water mesh exists strictly above the solid bed.
    bool hasWater = (waterD > 1e-4) && (solidZ < waterZ - 0.04);

    // Dry / solid / void texels store exact solidTopZ in R and A = -1.0 (unambiguous dry sentinel)
    // so cx_flrip_cs and cx_flpart_cs never mistake dry land at ANY elevation for open water.
    if (!hasWater)
    {
        float dryZ = solidD > 1e-4 ? solidZ : (refZ + 4.0);
        imageStore(uFlObsOut, tc, vec4(dryZ, 0.0, 0.0, -1.0));
        return;
    }

    vec2 grad = vec2(0.0);
    float minDist = 3.0;
    float occSum = 0.0;
    float occW = 0.0;

    // Circular Euclidean neighborhood (r <= 2.24 texels = ~0.56 m at 0.25 m/texel) avoids box halos.
    for (int dy = -2; dy <= 2; dy++)
    {
        for (int dx = -2; dx <= 2; dx++)
        {
            if (dx == 0 && dy == 0) continue;
            float r2 = float(dx * dx + dy * dy);
            if (r2 > 5.2) continue;

            float nbSD, nbWD;
            float nbSZ = CxObsDepthZ(uFlSolidDep, tc + ivec2(dx, dy), zBot, zTop, nbSD);
            float nbWZ = CxObsDepthZ(uFlWaterDep, tc + ivec2(dx, dy), zBot, zTop, nbWD);

            // Real solid wall, quay, bollard, boulder, or ship hull rising to or above local water level.
            float nbSolid = (nbSD > 1e-4) ? smoothstep(waterZ - 0.10, waterZ + 0.06, nbSZ) : 0.0;
            // Ignore empty off-map voids so map edges never emit false wall foam/splashes.
            if (nbSD <= 1e-4 && nbWD <= 1e-4) continue;

            float gw = exp(-r2 * 0.55);
            occSum += nbSolid * gw;
            occW += gw;

            if (nbSolid > 0.04)
            {
                float d = sqrt(r2);
                grad -= vec2(float(dx), float(dy)) * ((gw / d) * nbSolid);
                float dEff = d + (1.0 - nbSolid) * 0.55;
                minDist = min(minDist, dEff);
            }
        }
    }

    float gLen = length(grad);
    vec2 wallN = gLen > 1e-4 ? (grad / gLen) : vec2(0.0);
    float wallAngEnc = gLen > 1e-4 ? (atan(wallN.y, wallN.x) + 4.0) : 0.0;

    // Smooth isotropic radial ramp blended with Gaussian solid occupancy -> round organic contours.
    float distEdge = smoothstep(2.25, 0.65, minDist);
    float blurEdge = smoothstep(0.02, 0.44, occSum / max(occW, 1e-4));
    float wallEdge = clamp(mix(distEdge, blurEdge, 0.40), 0.0, 1.0);

    // Shallow half-submerged beams, rocks, and ledges inside real water also churn contact foam.
    if (solidD > 1e-4 && solidZ > waterZ - 0.45 && solidZ <= waterZ - 0.04)
    {
        float subEdge = smoothstep(waterZ - 0.45, waterZ - 0.08, solidZ) * 0.65;
        wallEdge = max(wallEdge, subEdge);
    }

    // ---- 8-Direction Basin Confinement, Wind Fetch & Water Depth (0.00 ms runtime; baked on capture) ----
    // Cast 8 compass rays up to 16 m to measure BOTH unobstructed horizontal fetch AND vertical water depth.
    // Shallow fountains, reflecting pools, and ankle-deep wading streams (depth < 0.65 m) stay flat and calm
    // regardless of diameter, preventing wave troughs from dipping below shallow basin floors, while deep
    // harbors & coastal seas (depth >= 1.85 m, or open sea with no floor in range) retain full ocean swells.
    float localDepth = (solidD > 1e-4) ? max(waterZ - solidZ, 0.0) : CX_FL_OBS_Z_BELOW;
    const vec2 dirs[8] = vec2[8](
        vec2( 1.0,  0.0), vec2( 0.7071068,  0.7071068),
        vec2( 0.0,  1.0), vec2(-0.7071068,  0.7071068),
        vec2(-1.0,  0.0), vec2(-0.7071068, -0.7071068),
        vec2( 0.0, -1.0), vec2( 0.7071068, -0.7071068)
    );
    float texPerM = CX_FL_OBS_RES / max(uFlObsBounds.z, 1.0);
    const float stepM = 0.85;
    const int maxSteps = 18; // up to ~15.3 m per ray (30.6 m full span)
    float clearM[8];
    float maxFetch = 0.0;
    float depthSum = localDepth;
    float depthCount = 1.0;
    float maxRayDepth = localDepth;

    for (int r = 0; r < 8; r++)
    {
        vec2 stepTex = dirs[r] * (stepM * texPerM);
        float dist = float(maxSteps) * stepM;
        for (int s = 1; s <= maxSteps; s++)
        {
            vec2 p = vec2(tc) + 0.5 + stepTex * float(s);
            // Leaving the 128 m obstacle map while still in water means open water continues past our window.
            if (p.x < 0.0 || p.y < 0.0 || p.x >= CX_FL_OBS_RES || p.y >= CX_FL_OBS_RES)
            {
                depthSum += CX_FL_OBS_Z_BELOW;
                depthCount += 1.0;
                maxRayDepth = CX_FL_OBS_Z_BELOW;
                break;
            }
            float stepDepth;
            if (!CxObsTexelWetDepth(ivec2(floor(p)), zBot, zTop, stepDepth))
            {
                dist = (float(s) - 0.5) * stepM;
                break;
            }
            depthSum += stepDepth;
            depthCount += 1.0;
            maxRayDepth = max(maxRayDepth, stepDepth);
        }
        clearM[r] = dist;
        maxFetch = max(maxFetch, dist);
    }

    // Compute the 4 opposing-axis diameters and sort them (s0 <= s1 <= s2 <= s3).
    // Using a blend of s1 and s2 cleanly separates tight creeks/ponds (3 of 4 axes <= 3.5..5.5 m)
    // from columns/bridge piers/quay corners in open harbors (2-3 axes >= 14..30 m)!
    float sp0 = clearM[0] + clearM[4];
    float sp1 = clearM[1] + clearM[5];
    float sp2 = clearM[2] + clearM[6];
    float sp3 = clearM[3] + clearM[7];
    float t;
    if (sp0 > sp1) { t = sp0; sp0 = sp1; sp1 = t; }
    if (sp2 > sp3) { t = sp2; sp2 = sp3; sp3 = t; }
    if (sp0 > sp2) { t = sp0; sp0 = sp2; sp2 = t; }
    if (sp1 > sp3) { t = sp1; sp1 = sp3; sp3 = t; }
    if (sp1 > sp2) { t = sp1; sp1 = sp2; sp2 = t; }
    float effSpan = sp1 * 0.35 + sp2 * 0.65;

    float avgDepth = depthSum / max(depthCount, 1.0);
    float basinDepth = mix(avgDepth, maxRayDepth, 0.35);
    float basinDepthOpen = smoothstep(0.65, 1.85, basinDepth);
    float localDepthOpen = smoothstep(0.18, 1.05, localDepth);
    float depthOpen = basinDepthOpen * localDepthOpen;

    float widthOpen = smoothstep(4.2, 13.5, effSpan);
    float fetchOpen = smoothstep(4.5, 14.5, maxFetch);
    float openness = clamp(widthOpen * (0.35 + 0.65 * fetchOpen) * depthOpen, 0.0, 1.0);

    vec4 outObs = vec4(waterZ, wallAngEnc, openness, wallEdge);
    if (any(isnan(outObs)) || any(isinf(outObs)))
        outObs = vec4(refZ, 0.0, 0.5, 0.0);

    imageStore(uFlObsOut, tc, outObs);
}
