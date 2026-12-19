// Live 256x256 2D incompressible Navier-Stokes divergence RHS, symmetric neighbor mask,
// and warm-started pressure seed pass.
// Outputs:
//   binding 0 (uFlNsDivOut, RG32F):  R = rhs = dx * div(uStar), G = packed 8-bit mask (-32768 if dry).
//     bits 0..3: open wet neighbor (-X, +X, -Y, +Y)
//     bits 4..7: open clipmap-border Dirichlet p = 0 (-X, +X, -Y, +Y)
//   binding 1 (uFlNsPresOut, RG32F): R = warm-started pressure, G = +1.0 (Red parity first).
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rg32f, binding = 0) uniform writeonly image2D uFlNsDivOut;
layout(rg32f, binding = 1) uniform writeonly image2D uFlNsPresOut;
uniform sampler2D uFlVel;       // intermediate velocity vStar: (ux, uy, 0, wet)
uniform sampler2D uFlNsPres;    // previous frame converged pressure (R = p)
uniform sampler2D uFlObstacle;  // 512x512 baked obstacle map

#include "cx_fluidblk.glsl"

const int   CX_FL_NS_N   = 256;
const float CX_FL_NS_INV = 1.0 / 256.0;

vec4 CxNsDivFetchObs(vec2 simUv, float refWaterZ)
{
    vec2 wxy = uFlOrigin.xy + simUv * uFlOrigin.z;
    vec2 obsUv = CxFluidObsUv(wxy);
    if (obsUv.x < 0.0 || obsUv.y < 0.0 || obsUv.x > 1.0 || obsUv.y > 1.0)
        return vec4(refWaterZ, 0.0, 1.0, 0.0);
    ivec2 otc = clamp(ivec2(floor(obsUv * CX_FL_OBS_RES)), ivec2(0), ivec2(511));
    vec4 o = texelFetch(uFlObstacle, otc, 0);
    if (any(isnan(o)) || any(isinf(o)))
        return vec4(refWaterZ, 0.0, 0.0, 0.0);
    return o;
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= CX_FL_NS_N || tc.y >= CX_FL_NS_N) return;

    vec4 vC = texelFetch(uFlVel, tc, 0);
    if (any(isnan(vC)) || any(isinf(vC)) || vC.a < 0.5)
    {
        imageStore(uFlNsDivOut, tc, vec4(0.0, -32768.0, 0.0, 0.0));
        imageStore(uFlNsPresOut, tc, vec4(0.0, 1.0, 0.0, 0.0));
        return;
    }

    vec2 uC = vC.xy;
    float nsDx = max(uFlOrigin.z * CX_FL_NS_INV, 0.08);
    float refWaterZ = uFlOcean.w;
    bool obsReady = (uFlCounts.z & 8) != 0;
    vec2 selfUv = (vec2(tc) + 0.5) * CX_FL_NS_INV;
    vec4 selfObs = obsReady ? CxNsDivFetchObs(selfUv, refWaterZ) : vec4(refWaterZ, 0.0, 1.0, 0.0);
    float selfWaterZ = obsReady ? selfObs.r : refWaterZ;

    const ivec2 dirs[4] = ivec2[4](ivec2(-1, 0), ivec2(1, 0), ivec2(0, -1), ivec2(0, 1));
    float fluxes[4] = float[4](0.0, 0.0, 0.0, 0.0);
    int mask = 0;

    for (int i = 0; i < 4; i++)
    {
        ivec2 nb = tc + dirs[i];
        bool isX = (i < 2);
        if (nb.x < 0 || nb.y < 0 || nb.x >= CX_FL_NS_N || nb.y >= CX_FL_NS_N)
        {
            mask |= (1 << (4 + i));
            fluxes[i] = isX ? uC.x : uC.y;
            continue;
        }

        vec4 vNb = texelFetch(uFlVel, nb, 0);
        bool openWet = !any(isnan(vNb)) && !any(isinf(vNb)) && (vNb.a > 0.5);
        if (openWet && obsReady)
        {
            vec2 nbUv = (vec2(nb) + 0.5) * CX_FL_NS_INV;
            vec4 nbObs = CxNsDivFetchObs(nbUv, refWaterZ);
            if (nbObs.a < -0.5 || abs(nbObs.r - selfWaterZ) > 0.45)
            {
                openWet = false;
            }
            else if (nsDx > 0.30)
            {
                // Midpoint check keeps thin 0.25 m piers watertight at High tier (0.50 m cell size).
                vec2 midUv = ((vec2(tc) + vec2(nb)) * 0.5 + 0.5) * CX_FL_NS_INV;
                vec4 midObs = CxNsDivFetchObs(midUv, refWaterZ);
                if (midObs.a < -0.5 || abs(midObs.r - selfWaterZ) > 0.45 || abs(midObs.r - nbObs.r) > 0.45)
                    openWet = false;
            }
        }

        if (openWet)
        {
            mask |= (1 << i);
            fluxes[i] = 0.5 * (isX ? (uC.x + vNb.x) : (uC.y + vNb.y));
        }
        else
        {
            fluxes[i] = 0.0;
        }
    }

    float rhs = nsDx * ((fluxes[1] - fluxes[0]) + (fluxes[3] - fluxes[2]));
    if (isnan(rhs) || isinf(rhs)) rhs = 0.0;
    imageStore(uFlNsDivOut, tc, vec4(rhs, float(mask), 0.0, 0.0));

    // Warm-start pressure using exact integer clipmap shift; G = +1.0 selects Red parity first.
    ivec2 nsShift = ivec2(round(uFlShift.xy * (float(CX_FL_NS_N) * uFlShift.w)));
    ivec2 prevTc = tc + nsShift;
    float warmP = 0.0;
    if ((uFlCounts.z & 1) == 0 && prevTc.x >= 0 && prevTc.y >= 0 && prevTc.x < CX_FL_NS_N && prevTc.y < CX_FL_NS_N)
    {
        float pOld = texelFetch(uFlNsPres, prevTc, 0).r;
        if (!isnan(pOld) && !isinf(pOld))
            warmP = clamp(pOld * 0.85, -25.0, 25.0);
    }
    imageStore(uFlNsPresOut, tc, vec4(warmP, 1.0, 0.0, 0.0));
}
