// Upsample the 128x128 diffused wave-diffraction openness field back into 512x512 uFlObstacle.b.
// Runs once right after cx_flobs_diff_cs (0.00 ms/frame during normal play). Uses wet-only
// line-of-sight-checked bilinear interpolation (verified against read-only SolidDep/WaterDep/WallSlice
// so uFlObsIO is touched strictly per-pixel with zero cross-thread data races) so wet texels right
// against ship hulls and stone quays smoothly inherit the diffracted field without bleeding across walls.
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform image2D uFlObsIO;
uniform sampler2D uFlFlowField; // 128x128 RG32F converged diffraction output (R = diffused openness)
uniform sampler2D uFlSolidDep;  // 512x512 D32F nearest; waterline-clipped solid seabed depth
uniform sampler2D uFlWaterDep;  // 512x512 D32F nearest; authored water elevations
uniform sampler2D uFlWallSlice; // 512x512 R8 nearest; exact 3D waterline wall slice

#include "cx_fluidblk.glsl"

const int   CX_FL_DIFF_N       = 128;
const float CX_FL_DIFF_DRY_LIM = 20000.0;

bool CxApplyTexelWet(ivec2 otc, float zBot, float zTop)
{
    ivec2 c = clamp(otc, ivec2(0), ivec2(511));
    float sD = texelFetch(uFlSolidDep, c, 0).r;
    float wD = texelFetch(uFlWaterDep, c, 0).r;
    float wC = texelFetch(uFlWallSlice, c, 0).r;
    if (isnan(wD) || isinf(wD) || wD <= 1e-4) return false;
    if (!isnan(wC) && !isinf(wC) && wC > (0.5 / 255.0)) return false;
    float sZ = (isnan(sD) || isinf(sD)) ? zBot : mix(zBot, zTop, clamp(sD, 0.0, 1.0));
    float wZ = mix(zBot, zTop, clamp(wD, 0.0, 1.0));
    return sZ < wZ - 0.04;
}

bool CxApplyLosWet(ivec2 fromTc, ivec2 cell, float zBot, float zTop)
{
    vec2 a = vec2(fromTc) + 0.5;
    vec2 b = vec2(cell * 4) + 2.0;
    for (int s = 1; s <= 3; s++)
    {
        ivec2 mid = ivec2(floor(mix(a, b, float(s) * 0.25)));
        if (!CxApplyTexelWet(mid, zBot, zTop))
            return false;
    }
    return true;
}

bool CxApplySampleCell(ivec2 tc, ivec2 cell, float zBot, float zTop, out float val)
{
    val = 0.0;
    if (cell.x < 0 || cell.y < 0 || cell.x >= CX_FL_DIFF_N || cell.y >= CX_FL_DIFF_N)
        return false;
    vec2 v = texelFetch(uFlFlowField, cell, 0).rg;
    float absG = abs(v.g);
    if (absG < 0.5 || absG > CX_FL_DIFF_DRY_LIM || isnan(v.r) || isinf(v.r))
        return false;
    if (!CxApplyLosWet(tc, cell, zBot, zTop))
        return false;
    val = clamp(v.r, 0.0, 1.0);
    return true;
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= 512 || tc.y >= 512) return;

    vec4 cur = imageLoad(uFlObsIO, tc);
    if (cur.a < -0.5) return;

    float refZ = uFlOcean.w;
    float zBot = refZ - CX_FL_OBS_Z_BELOW;
    float zTop = refZ + CX_FL_OBS_Z_ABOVE;

    vec2 fc = (vec2(tc) + 0.5) * 0.25 - 0.5;
    ivec2 c0 = ivec2(floor(fc));
    vec2 f = clamp(fract(fc), vec2(0.0), vec2(1.0));

    float sum = 0.0;
    float wSum = 0.0;
    float val;
    if (CxApplySampleCell(tc, c0 + ivec2(0, 0), zBot, zTop, val)) { float w = (1.0 - f.x) * (1.0 - f.y); sum += val * w; wSum += w; }
    if (CxApplySampleCell(tc, c0 + ivec2(1, 0), zBot, zTop, val)) { float w = f.x * (1.0 - f.y);         sum += val * w; wSum += w; }
    if (CxApplySampleCell(tc, c0 + ivec2(0, 1), zBot, zTop, val)) { float w = (1.0 - f.x) * f.y;         sum += val * w; wSum += w; }
    if (CxApplySampleCell(tc, c0 + ivec2(1, 1), zBot, zTop, val)) { float w = f.x * f.y;                 sum += val * w; wSum += w; }

    float diffO;
    if (wSum > 1e-4)
    {
        diffO = sum / wSum;
    }
    else
    {
        // Wet sliver adjacent to a wall whose own 128x128 cell was blocked: pick nearest LoS-visible wet cell.
        ivec2 home = clamp(tc / 4, ivec2(0), ivec2(CX_FL_DIFF_N - 1));
        const ivec2 ring[8] = ivec2[8](
            ivec2(-1,  0), ivec2( 1,  0), ivec2( 0, -1), ivec2( 0,  1),
            ivec2(-1, -1), ivec2( 1, -1), ivec2(-1,  1), ivec2( 1,  1)
        );
        for (int i = 0; i < 8; i++)
        {
            if (CxApplySampleCell(tc, home + ring[i], zBot, zTop, val))
            {
                sum += val;
                wSum += 1.0;
            }
        }
        diffO = wSum > 0.5 ? (sum / wSum) : clamp(cur.b, 0.0, 1.0);
    }

    if (isnan(diffO) || isinf(diffO)) diffO = clamp(cur.b, 0.0, 1.0);
    imageStore(uFlObsIO, tc, vec4(cur.r, cur.g, diffO, cur.a));
}
