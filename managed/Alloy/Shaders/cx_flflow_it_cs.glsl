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

bool CxFlCellWet(ivec2 cell)
{
    if (cell.x < 0 || cell.y < 0 || cell.x >= CX_FL_FLOW_N || cell.y >= CX_FL_FLOW_N)
        return false;
    ivec2 b = cell * 4;
    // Require at least 3 of the 4 center texels wet so a 1-texel vertical wall (bridge pier, bulkhead)
    // cleanly blocks potential flow while keeping narrow 2 m creeks unobstructed.
    int wetCnt = 0;
    if (texelFetch(uFlObstacle, b + ivec2(1, 1), 0).a >= -0.5) wetCnt++;
    if (texelFetch(uFlObstacle, b + ivec2(2, 1), 0).a >= -0.5) wetCnt++;
    if (texelFetch(uFlObstacle, b + ivec2(1, 2), 0).a >= -0.5) wetCnt++;
    if (texelFetch(uFlObstacle, b + ivec2(2, 2), 0).a >= -0.5) wetCnt++;
    return wetCnt >= 3;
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

    if (!CxFlCellWet(tc))
    {
        imageStore(uFlFlowOut, tc, vec4(0.0));
        return;
    }

    vec2 rawBias = uFlRiver.xy;
    vec2 biasDir = dot(rawBias, rawBias) > 1e-4 ? normalize(rawBias) : vec2(0.70710678, -0.70710678);
    float drive = dot(vec2(tc) - vec2(63.5), biasDir);

    vec2 prev = texelFetch(uFlFlowField, tc, 0).rg;
    if (prev.g < 0.5)
    {
        // Pass 0 initialization: seed linear downstream potential across every wet cell.
        imageStore(uFlFlowOut, tc, vec4(drive, 1.0, 0.0, 0.0));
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
            if (nbVal.g > 0.5)
            {
                sumPhi += nbVal.r;
                wSum += 1.0;
            }
            else if (CxFlCellVoid(nb))
            {
                // Open area border exit/inlet: Dirichlet anchor to downstream potential.
                sumPhi += drive + dot(vec2(offs[i]), biasDir);
                wSum += 1.0;
            }
            // Else solid riverbank/boulder/pier: Neumann wall (dPhi/dn = 0, omit from average).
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
    if (isnan(nextPhi) || isinf(nextPhi)) nextPhi = drive;
    imageStore(uFlFlowOut, tc, vec4(nextPhi, 1.0, 0.0, 0.0));
}
