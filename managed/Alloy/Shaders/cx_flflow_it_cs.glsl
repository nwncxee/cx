// GPU 2D Laplace / Screened-Poisson channel potential-flow relaxation (128x128 over uFlObsBounds).
// Runs ONLY on area entry / obstacle re-capture (0.00 ms per frame during normal play) so winding
// rivers automatically hug riverbanks, curve smoothly around 90-degree bends & peninsulas, and
// split around piers/boulders with ZERO NWN tile-rotation seams.
// Ping-pong state (RG32F): R = velocity potential phi, G = wet/initialized flag (1.0 wet, 0.0 dry/cold).
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rg32f, binding = 0) uniform writeonly image2D uFlFlowOut;
uniform sampler2D uFlFlowField; // Previous RG32F potential buffer (0 before pass 0)
uniform sampler2D uFlObstacle;  // 512x512 baked obstacle map: wet iff a >= -0.5
uniform sampler2D uFlSolidDep;  // 512x512 top-down solid depth: <= 1e-4 means void outside area bounds

#include "cx_fluidblk.glsl"

const int CX_FL_FLOW_N = 128;

bool CxFlCellWet(ivec2 cell, out float waterZ)
{
    waterZ = 0.0;
    if (cell.x < 0 || cell.y < 0 || cell.x >= CX_FL_FLOW_N || cell.y >= CX_FL_FLOW_N)
        return false;
    ivec2 b = cell * 4;
    // Require at least 3 of the 4 center texels wet so a 1-texel vertical wall (bridge pier, bulkhead)
    // cleanly blocks potential flow while keeping narrow 2 m creeks unobstructed.
    int wetCnt = 0;
    float zSum = 0.0;
    vec4 s0 = texelFetch(uFlObstacle, b + ivec2(1, 1), 0);
    vec4 s1 = texelFetch(uFlObstacle, b + ivec2(2, 1), 0);
    vec4 s2 = texelFetch(uFlObstacle, b + ivec2(1, 2), 0);
    vec4 s3 = texelFetch(uFlObstacle, b + ivec2(2, 2), 0);
    if (s0.a >= -0.5) { wetCnt++; zSum += s0.r; }
    if (s1.a >= -0.5) { wetCnt++; zSum += s1.r; }
    if (s2.a >= -0.5) { wetCnt++; zSum += s2.r; }
    if (s3.a >= -0.5) { wetCnt++; zSum += s3.r; }
    if (wetCnt < 3) return false;
    waterZ = zSum / float(wetCnt);
    return true;
}

bool CxFlCellVoid(ivec2 cell)
{
    if (cell.x < 0 || cell.y < 0 || cell.x >= CX_FL_FLOW_N || cell.y >= CX_FL_FLOW_N)
        return true;
    ivec2 b = cell * 4 + ivec2(2, 2);
    float solidD = texelFetch(uFlSolidDep, b, 0).r;
    return solidD <= 1e-4;
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= CX_FL_FLOW_N || tc.y >= CX_FL_FLOW_N) return;

    float selfWaterZ;
    if (!CxFlCellWet(tc, selfWaterZ))
    {
        imageStore(uFlFlowOut, tc, vec4(0.0));
        return;
    }

    vec2 rawBias = uFlRiver.xy;
    vec2 biasDir = dot(rawBias, rawBias) > 1e-4 ? normalize(rawBias) : vec2(0.70710678, -0.70710678);
    float drive = dot(vec2(tc) - vec2(63.5), biasDir);

    // Waterfall sink/source boundary forcing: upper brink pulls water toward the crest, lower plunge pushes outward.
    int fallCount = clamp(uFlFallCtrl.x, 0, CX_FLUID_MAX_WATERFALLS);
    float fallForce = 0.0;
    float fallWeight = 0.0;
    if (fallCount > 0)
    {
        vec2 cellWorldXY = uFlObsBounds.xy + ((vec2(tc) + 0.5) / float(CX_FL_FLOW_N)) * uFlObsBounds.z;
        for (int f = 0; f < fallCount; f++)
        {
            vec4 seg = uFlFallSeg[f];
            vec4 meta = uFlFallMeta[f];
            float topZ = meta.x;
            float botZ = meta.y;
            vec2 outDir = dot(meta.zw, meta.zw) > 1e-4 ? normalize(meta.zw) : vec2(0.0, 1.0);
            float segT;
            vec2 closest = CxFlClosestOnSeg(cellWorldXY, seg.xy, seg.zw, segT);
            vec2 diff = cellWorldXY - closest;
            float dist = length(diff);
            if (dist > 3.2) continue;
            float along = dot(diff, outDir);
            float nearFall = 1.0 - smoothstep(0.6, 3.2, dist);
            if (abs(selfWaterZ - topZ) < 0.75 && along <= 1.2)
            {
                // Upper brink sink: higher potential pulls fluid downstream toward the lip (grad(phi) = flow dir).
                fallForce += (drive + 18.0) * nearFall;
                fallWeight += nearFall;
            }
            else if (abs(selfWaterZ - botZ) < 0.75 && along >= -1.2)
            {
                // Lower plunge source: lower potential drives outward current away from the waterfall base.
                fallForce += (drive - 18.0) * nearFall;
                fallWeight += nearFall;
            }
        }
    }

    vec2 prev = texelFetch(uFlFlowField, tc, 0).rg;
    if (prev.g < 0.5)
    {
        // Pass 0 initialization: seed linear downstream potential across every wet cell.
        float initPhi = fallWeight > 1e-3 ? mix(drive, fallForce / fallWeight, clamp(fallWeight, 0.0, 1.0)) : drive;
        imageStore(uFlFlowOut, tc, vec4(initPhi, 1.0, 0.0, 0.0));
        return;
    }

    const ivec2 offs[4] = ivec2[4](ivec2(-1, 0), ivec2(1, 0), ivec2(0, -1), ivec2(0, 1));
    float sumPhi = 0.0;
    float wSum = 0.0;
    for (int i = 0; i < 4; i++)
    {
        ivec2 nb = tc + offs[i];
        if (nb.x >= 0 && nb.y >= 0 && nb.x < CX_FL_FLOW_N && nb.y < CX_FL_FLOW_N)
        {
            vec2 nbVal = texelFetch(uFlFlowField, nb, 0).rg;
            float nbWaterZ;
            if (nbVal.g > 0.5 && CxFlCellWet(nb, nbWaterZ) && abs(nbWaterZ - selfWaterZ) <= 0.45)
            {
                sumPhi += nbVal.r;
                wSum += 1.0;
            }
            else if (nbVal.g <= 0.5 && CxFlCellVoid(nb))
            {
                // Open area border exit/inlet: Dirichlet anchor to downstream potential.
                sumPhi += drive + dot(vec2(offs[i]), biasDir);
                wSum += 1.0;
            }
            // Else solid riverbank/boulder/pier or water elevation cliff: Neumann wall (dPhi/dn = 0).
        }
        else
        {
            sumPhi += drive + dot(vec2(offs[i]), biasDir);
            wSum += 1.0;
        }
    }

    // Weak screened-Poisson anchor keeps enclosed areas flowing smoothly without distorting sharp bends.
    const float alpha = 0.0025;
    float nextPhi = (wSum > 0.0) ? (sumPhi + alpha * drive) / (wSum + alpha) : drive;
    if (fallWeight > 1e-3)
        nextPhi = mix(nextPhi, fallForce / fallWeight, clamp(fallWeight * 0.45, 0.0, 0.65));
    if (isnan(nextPhi) || isinf(nextPhi)) nextPhi = drive;
    imageStore(uFlFlowOut, tc, vec4(nextPhi, 1.0, 0.0, 0.0));
}
