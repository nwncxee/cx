// Top-down 3D waterline obstacle, water-presence, water-depth, and basin fetch/openness baker (512x512 RGBA16F over 128 m).
// Combines waterline-clipped solid seabed depth (uFlSolidDep), authored water elevations (uFlWaterDep),
// and exact 3D triangle-plane waterline wall intersections (uFlWallSlice) so overhead geometry (bowsprits,
// yardarms, sails, bridge decks, overhanging pier planks, roofs, tree canopies) never stamps false walls
// while strictly vertical walls (quays, ship hulls, bridge piers, pilings) are captured cleanly.
// Output encoding (unambiguous across multi-elevation areas, zero extra textures):
//   Dry / void texels (!hasWater): R = solidTopZ (m), G = 0, B = 0, A = -1.0 (explicit dry sentinel).
//   Wet water texels (hasWater):   R = localWaterZ (m),
//                                  G = wallAngleEncoded (> 0.5 => wallN = vec2(cos(G-4), sin(G-4)), 0 => no wall),
//                                  B = openness [0..1] (basin width, wind fetch & basin depth: ~0 in fountains/creeks, 1 in deep harbors/seas),
//                                  A = wallEdge [0..1] (smooth isotropic circular Euclidean distance to nearest solid).
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform writeonly image2D uFlObsOut;
uniform sampler2D uFlSolidDep;  // 512x512 D32F nearest; reversed ortho, waterline-clipped & alpha-tested
uniform sampler2D uFlWaterDep;  // 512x512 D32F nearest; reversed ortho of non-hosted AlloyClass.Water meshes
uniform sampler2D uFlWallSlice; // 512x512 R8 nearest; exact 3D waterline triangle-slice height above waterZ

#include "cx_fluidblk.glsl"

float CxObsDepthZ(sampler2D dep, ivec2 tc, float zBot, float zTop, out float rawD)
{
    rawD = texelFetch(dep, clamp(tc, ivec2(0), ivec2(511)), 0).r;
    if (isnan(rawD) || isinf(rawD)) { rawD = 0.0; return zBot; }
    rawD = clamp(rawD, 0.0, 1.0);
    return mix(zBot, zTop, rawD);
}

float CxObsWallSlice(ivec2 tc)
{
    float w = texelFetch(uFlWallSlice, clamp(tc, ivec2(0), ivec2(511)), 0).r;
    if (isnan(w) || isinf(w)) return 0.0;
    return clamp(w, 0.0, 1.0);
}

bool CxObsTexelWetDepth(ivec2 tc, float zBot, float zTop, out float depthM)
{
    float sD, wD;
    float sZ = CxObsDepthZ(uFlSolidDep, tc, zBot, zTop, sD);
    float wZ = CxObsDepthZ(uFlWaterDep, tc, zBot, zTop, wD);
    bool hitWall = CxObsWallSlice(tc) > (0.5 / 255.0);
    bool wet = (wD > 1e-4) && (sZ < wZ - 0.04) && !hitWall;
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
    float wallCode = CxObsWallSlice(tc);
    bool hasWallSlice = wallCode > (0.5 / 255.0);

    // True open water ONLY where an authored NWN water mesh exists strictly above the solid bed
    // and no 3D solid wall triangle crosses the waterline plane here.
    bool hasWater = (waterD > 1e-4) && (solidZ < waterZ - 0.04) && !hasWallSlice;

    // Dry / solid / void texels store exact solidTopZ (or sliced wall top height) in R and A = -1.0
    // so cx_flrip_cs and cx_flpart_cs never mistake dry land at ANY elevation for open water.
    if (!hasWater)
    {
        float dryZ;
        if (hasWallSlice)
        {
            float sliceTopZ = (waterD > 1e-4 ? waterZ : refZ) + wallCode * CX_FL_WALL_HEIGHT_MAX;
            dryZ = solidD > 1e-4 ? max(solidZ, sliceTopZ) : sliceTopZ;
        }
        else
        {
            dryZ = solidD > 1e-4 ? solidZ : (refZ + 4.0);
        }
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

            ivec2 nbTc = tc + ivec2(dx, dy);
            float nbSD, nbWD;
            float nbSZ = CxObsDepthZ(uFlSolidDep, nbTc, zBot, zTop, nbSD);
            float nbWZ = CxObsDepthZ(uFlWaterDep, nbTc, zBot, zTop, nbWD);
            bool nbWall = CxObsWallSlice(nbTc) > (0.5 / 255.0);

            // Ignore empty off-map voids so map edges never emit false wall foam/splashes.
            if (nbSD <= 1e-4 && nbWD <= 1e-4 && !nbWall) continue;

            // Real solid wall, quay, bollard, boulder, bridge pier, or ship hull intersecting the waterline.
            float nbSolid = nbWall
                ? 1.0
                : ((nbSD > 1e-4) ? smoothstep(waterZ - 0.10, waterZ + 0.06, nbSZ) : 0.0);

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

    // ---- 16-Direction Smooth Angular Fetch & Basin Depth (0.00 ms runtime; baked on capture) ----
    // Cast 16 evenly spaced rays (22.5 deg apart, 1.0 texel/step = 0.25 m, 60 steps = 15 m/ray)
    // and integrate smoothly across all 8 opposing axes (avoiding brittle order-statistic jumps
    // that carve sharp 45-degree polygons between docked ships and piers). The subsequent wet-only
    // Red-Black SOR diffraction pass (cx_flobs_diff_cs) propagates open-harbor wave energy smoothly
    // around corners and into connected slips while keeping enclosed fountains and inland creeks calm.
    float localDepth = (solidD > 1e-4) ? max(waterZ - solidZ, 0.0) : CX_FL_OBS_Z_BELOW;
    const vec2 dirs[16] = vec2[16](
        vec2( 1.0000000,  0.0000000), vec2( 0.9238795,  0.3826834),
        vec2( 0.7071068,  0.7071068), vec2( 0.3826834,  0.9238795),
        vec2( 0.0000000,  1.0000000), vec2(-0.3826834,  0.9238795),
        vec2(-0.7071068,  0.7071068), vec2(-0.9238795,  0.3826834),
        vec2(-1.0000000,  0.0000000), vec2(-0.9238795, -0.3826834),
        vec2(-0.7071068, -0.7071068), vec2(-0.3826834, -0.9238795),
        vec2( 0.0000000, -1.0000000), vec2( 0.3826834, -0.9238795),
        vec2( 0.7071068, -0.7071068), vec2( 0.9238795, -0.3826834)
    );
    float mPerTex = max(uFlObsBounds.z, 1.0) / CX_FL_OBS_RES;
    const int maxSteps = 60; // 15.0 m per ray (30.0 m full span at 0.25 m/texel)
    float clearM[16];
    float maxFetch = 0.0;
    float depthSum = localDepth;
    float depthCount = 1.0;
    float maxRayDepth = localDepth;

    for (int r = 0; r < 16; r++)
    {
        vec2 stepTex = dirs[r];
        float dist = float(maxSteps) * mPerTex;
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
                dist = (float(s) - 0.5) * mPerTex;
                break;
            }
            depthSum += stepDepth;
            depthCount += 1.0;
            maxRayDepth = max(maxRayDepth, stepDepth);
        }
        clearM[r] = dist;
        maxFetch = max(maxFetch, dist);
    }

    // Smooth continuous angular integration over all 8 opposing-axis diameters:
    // keeps <= 4 m enclosed creeks and <= 5 m fountains near 0 while open harbors score 1.0
    // with no discontinuous corner jump when a single ray clears a dock or ship hull.
    float axOpenSum = 0.0;
    for (int a = 0; a < 8; a++)
    {
        float spanM = clearM[a] + clearM[a + 8];
        axOpenSum += smoothstep(5.0, 14.0, spanM);
    }
    float meanAxisOpen = axOpenSum * 0.125;

    float avgDepth = depthSum / max(depthCount, 1.0);
    float basinDepth = mix(avgDepth, maxRayDepth, 0.35);
    float basinDepthOpen = smoothstep(0.65, 1.85, basinDepth);

    float widthOpen = smoothstep(0.28, 0.72, meanAxisOpen);
    float fetchOpen = smoothstep(4.5, 14.5, maxFetch);
    float openness = clamp(widthOpen * (0.35 + 0.65 * fetchOpen) * basinDepthOpen, 0.0, 1.0);

    vec4 outObs = vec4(waterZ, wallAngEnc, openness, wallEdge);
    if (any(isnan(outObs)) || any(isinf(outObs)))
        outObs = vec4(refZ, 0.0, 0.5, 0.0);

    imageStore(uFlObsOut, tc, outObs);
}
