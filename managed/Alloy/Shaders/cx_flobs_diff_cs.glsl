// Wet-only 2D screened-Poisson wave diffraction solver (128x128 RG32F over uFlObsBounds).
// Runs ONLY on obstacle capture (0.00 ms/frame during normal play) using Red-Black SOR to solve
//   O - L^2 * laplacian(O) = O_raw  (L = 10 m, Neumann dO/dn = 0 across all solid walls).
// Open-harbor wave energy smoothly diffracts around ship bows, pier corners, and into docked
// boat slips without sharp angular ray-shadow polygons, while enclosed fountains/ponds and
// disconnected inland creeks remain strictly isolated with zero cross-wall leakage.
// Ping-pong RG32F state:
//   R = current diffused openness in [0..1]
//   G = 0.0 (cold seed), -32768.0 (dry barrier), or +/- (1 + (rawQ << 4) + mask4) in [1..16384]
//       where sign encodes Red/Black parity for the next half-step and mask4 encodes symmetric
//       4-neighbor open wet passages verified down to 0.25 m texels on uFlObstacle.
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rg32f, binding = 0) uniform writeonly image2D uFlFlowOut;
uniform sampler2D uFlFlowField; // Previous 128x128 RG32F diffraction ping-pong buffer (0 on pass 0)
uniform sampler2D uFlObstacle;  // 512x512 baked obstacle map: wet iff a >= -0.5, raw openness in b

#include "cx_fluidblk.glsl"

const int   CX_FL_DIFF_N        = 128;
const float CX_FL_DIFF_DRY_G    = -32768.0;
const float CX_FL_DIFF_DRY_LIM  = 20000.0;
const float CX_FL_DIFF_LENGTH_M = 10.0;
const float CX_FL_DIFF_OMEGA    = 1.72;

bool CxDiffTexelWet(ivec2 otc)
{
    return texelFetch(uFlObstacle, clamp(otc, ivec2(0), ivec2(511)), 0).a >= -0.5;
}

bool CxDiffCellWet(ivec2 cell)
{
    if (cell.x < 0 || cell.y < 0 || cell.x >= CX_FL_DIFF_N || cell.y >= CX_FL_DIFF_N)
        return false;
    ivec2 b = cell * 4;
    int wetCnt = 0;
    if (CxDiffTexelWet(b + ivec2(1, 1))) wetCnt++;
    if (CxDiffTexelWet(b + ivec2(2, 1))) wetCnt++;
    if (CxDiffTexelWet(b + ivec2(1, 2))) wetCnt++;
    if (CxDiffTexelWet(b + ivec2(2, 2))) wetCnt++;
    return wetCnt >= 3;
}

/// Exact symmetric passage check between cell and cell+dir: verifies both endpoints are wet
/// and no 1-texel (0.25 m) vertical wall cuts across the 4-texel bridge between their centers.
bool CxDiffEdgeOpen(ivec2 cell, ivec2 dir)
{
    if (!CxDiffCellWet(cell + dir)) return false;
    ivec2 b = cell * 4;
    if (dir.x == 1)
    {
        for (int tx = 2; tx <= 5; tx++)
            if (!CxDiffTexelWet(ivec2(b.x + tx, b.y + 1)) && !CxDiffTexelWet(ivec2(b.x + tx, b.y + 2)))
                return false;
        return true;
    }
    if (dir.x == -1)
    {
        for (int tx = -2; tx <= 1; tx++)
            if (!CxDiffTexelWet(ivec2(b.x + tx, b.y + 1)) && !CxDiffTexelWet(ivec2(b.x + tx, b.y + 2)))
                return false;
        return true;
    }
    if (dir.y == 1)
    {
        for (int ty = 2; ty <= 5; ty++)
            if (!CxDiffTexelWet(ivec2(b.x + 1, b.y + ty)) && !CxDiffTexelWet(ivec2(b.x + 2, b.y + ty)))
                return false;
        return true;
    }
    for (int ty = -2; ty <= 1; ty++)
        if (!CxDiffTexelWet(ivec2(b.x + 1, b.y + ty)) && !CxDiffTexelWet(ivec2(b.x + 2, b.y + ty)))
            return false;
    return true;
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= CX_FL_DIFF_N || tc.y >= CX_FL_DIFF_N) return;

    vec2 prev = texelFetch(uFlFlowField, tc, 0).rg;
    float absG = abs(prev.g);

    // Pass 0 initialization (buffer cleared to 0.0): seed raw openness + symmetric 4-neighbor wall mask.
    if (absG < 0.5)
    {
        if (!CxDiffCellWet(tc))
        {
            imageStore(uFlFlowOut, tc, vec4(0.0, CX_FL_DIFF_DRY_G, 0.0, 0.0));
            return;
        }
        ivec2 b = tc * 4;
        float rawSum = 0.0;
        float rawCnt = 0.0;
        for (int oy = 1; oy <= 2; oy++)
        {
            for (int ox = 1; ox <= 2; ox++)
            {
                vec4 o = texelFetch(uFlObstacle, b + ivec2(ox, oy), 0);
                if (o.a >= -0.5 && !isnan(o.b) && !isinf(o.b))
                {
                    rawSum += clamp(o.b, 0.0, 1.0);
                    rawCnt += 1.0;
                }
            }
        }
        float rawO = rawCnt > 0.5 ? (rawSum / rawCnt) : 0.0;
        int rawQ = clamp(int(round(rawO * 1023.0)), 0, 1023);
        int mask4 = 0;
        if (CxDiffEdgeOpen(tc, ivec2(-1,  0))) mask4 |= 1;
        if (CxDiffEdgeOpen(tc, ivec2( 1,  0))) mask4 |= 2;
        if (CxDiffEdgeOpen(tc, ivec2( 0, -1))) mask4 |= 4;
        if (CxDiffEdgeOpen(tc, ivec2( 0,  1))) mask4 |= 8;
        float packedG = float(1 + (rawQ << 4) + mask4);
        imageStore(uFlFlowOut, tc, vec4(rawO, packedG, 0.0, 0.0));
        return;
    }

    // Dry barrier cell: keep sentinel intact.
    if (absG > CX_FL_DIFF_DRY_LIM)
    {
        imageStore(uFlFlowOut, tc, vec4(0.0, CX_FL_DIFF_DRY_G, 0.0, 0.0));
        return;
    }

    // Red-Black SOR half-step: sign of G selects active color, then flips for the next pass.
    int parity = prev.g > 0.0 ? 0 : 1;
    float nextG = -prev.g;
    float curO = (isnan(prev.r) || isinf(prev.r)) ? 0.0 : clamp(prev.r, 0.0, 1.0);

    if (((tc.x + tc.y) & 1) != parity)
    {
        imageStore(uFlFlowOut, tc, vec4(curO, nextG, 0.0, 0.0));
        return;
    }

    int payload = max(int(round(absG)) - 1, 0);
    int mask4 = payload & 15;
    float rawO = clamp(float(payload >> 4) * (1.0 / 1023.0), 0.0, 1.0);

    float acc = 0.0;
    float deg = 0.0;
    if ((mask4 & 1) != 0) { acc += clamp(texelFetch(uFlFlowField, tc + ivec2(-1,  0), 0).r, 0.0, 1.0); deg += 1.0; }
    if ((mask4 & 2) != 0) { acc += clamp(texelFetch(uFlFlowField, tc + ivec2( 1,  0), 0).r, 0.0, 1.0); deg += 1.0; }
    if ((mask4 & 4) != 0) { acc += clamp(texelFetch(uFlFlowField, tc + ivec2( 0, -1), 0).r, 0.0, 1.0); deg += 1.0; }
    if ((mask4 & 8) != 0) { acc += clamp(texelFetch(uFlFlowField, tc + ivec2( 0,  1), 0).r, 0.0, 1.0); deg += 1.0; }

    float cellM = max(uFlObsBounds.z * (1.0 / float(CX_FL_DIFF_N)), 0.25);
    float lCells = CX_FL_DIFF_LENGTH_M / cellM;
    float alpha = lCells * lCells;
    float gs = (rawO + alpha * acc) / (1.0 + alpha * deg);
    float nextO = clamp(curO + CX_FL_DIFF_OMEGA * (gs - curO), 0.0, 1.0);
    if (isnan(nextO) || isinf(nextO)) nextO = rawO;

    imageStore(uFlFlowOut, tc, vec4(nextO, nextG, 0.0, 0.0));
}
