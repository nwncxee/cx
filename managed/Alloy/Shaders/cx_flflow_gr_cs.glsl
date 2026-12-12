// Extract smooth 2D river streamline velocity field (uFlFlowField, 128x128 RGBA16F) from the
// converged Laplace velocity potential (uFlFlowField RG32F input: R = phi, G = wet mask).
// Output channels: R = unitFlowX, G = unitFlowY, B = Venturi speed factor [0.72..1.32], A = wetMask.
// Dry shoreline texels within 2 cells extrapolate wet neighbor velocity so bilinear sampling
// along riverbanks stays seamless and never fades toward zero.
#version 460 core
layout(local_size_x = 16, local_size_y = 16, local_size_z = 1) in;

layout(rgba16f, binding = 0) uniform writeonly image2D uFlFlowOut;
uniform sampler2D uFlFlowField; // Converged RG32F potential (R = phi, G = wetMask)

#include "cx_fluidblk.glsl"

const int CX_FL_FLOW_N = 128;

vec2 CxFlLocalGrad(ivec2 p, out bool valid)
{
    valid = false;
    if (p.x < 0 || p.y < 0 || p.x >= CX_FL_FLOW_N || p.y >= CX_FL_FLOW_N)
        return vec2(0.0);
    vec2 c = texelFetch(uFlFlowField, p, 0).rg;
    if (c.g < 0.5) return vec2(0.0);
    valid = true;

    vec2 l = p.x > 0 ? texelFetch(uFlFlowField, p + ivec2(-1, 0), 0).rg : vec2(0.0);
    vec2 r = p.x + 1 < CX_FL_FLOW_N ? texelFetch(uFlFlowField, p + ivec2(1, 0), 0).rg : vec2(0.0);
    vec2 d = p.y > 0 ? texelFetch(uFlFlowField, p + ivec2(0, -1), 0).rg : vec2(0.0);
    vec2 u = p.y + 1 < CX_FL_FLOW_N ? texelFetch(uFlFlowField, p + ivec2(0, 1), 0).rg : vec2(0.0);

    // Exact Neumann wall reflection on dry neighbors guarantees zero velocity normal to riverbanks.
    float phiL = l.g > 0.5 ? l.r : c.r;
    float phiR = r.g > 0.5 ? r.r : c.r;
    float phiD = d.g > 0.5 ? d.r : c.r;
    float phiU = u.g > 0.5 ? u.r : c.r;
    float dxDen = (l.g > 0.5 && r.g > 0.5) ? 0.5 : 1.0;
    float dyDen = (d.g > 0.5 && u.g > 0.5) ? 0.5 : 1.0;
    return vec2((phiR - phiL) * dxDen, (phiU - phiD) * dyDen);
}

void main()
{
    ivec2 tc = ivec2(gl_GlobalInvocationID.xy);
    if (tc.x >= CX_FL_FLOW_N || tc.y >= CX_FL_FLOW_N) return;

    vec2 rawBias = uFlRiver.xy;
    vec2 biasDir = dot(rawBias, rawBias) > 1e-4 ? normalize(rawBias) : vec2(0.70710678, -0.70710678);

    bool centerWet;
    vec2 gCenter = CxFlLocalGrad(tc, centerWet);

    if (centerWet)
    {
        // 3x3 wet-only Gaussian smoothing erases grid stair-stepping around curved banks.
        vec2 gSum = vec2(0.0);
        float wSum = 0.0;
        for (int oy = -1; oy <= 1; oy++)
        {
            for (int ox = -1; ox <= 1; ox++)
            {
                bool ok;
                vec2 g = CxFlLocalGrad(tc + ivec2(ox, oy), ok);
                if (!ok) continue;
                float w = (ox == 0 && oy == 0) ? 4.0 : ((ox == 0 || oy == 0) ? 2.0 : 1.0);
                gSum += g * w;
                wSum += w;
            }
        }
        vec2 gAvg = wSum > 1e-4 ? (gSum / wSum) : gCenter;
        float mag = length(gAvg);
        vec2 dir = mag > 1e-4 ? (gAvg / mag) : biasDir;
        float speedBoost = clamp(mag / 0.85, 0.72, 1.32);
        if (any(isnan(dir)) || any(isinf(dir))) dir = biasDir;
        imageStore(uFlFlowOut, tc, vec4(dir.x, dir.y, speedBoost, 1.0));
        return;
    }

    // Extrapolate smooth velocity 2 texels into dry banks so bilinear shoreline taps stay valid.
    vec2 extSum = vec2(0.0);
    float extW = 0.0;
    for (int oy = -2; oy <= 2; oy++)
    {
        for (int ox = -2; ox <= 2; ox++)
        {
            if (ox == 0 && oy == 0) continue;
            bool ok;
            vec2 g = CxFlLocalGrad(tc + ivec2(ox, oy), ok);
            if (!ok) continue;
            float w = 1.0 / float(ox * ox + oy * oy);
            extSum += g * w;
            extW += w;
        }
    }
    if (extW > 1e-4)
    {
        vec2 gAvg = extSum / extW;
        float mag = length(gAvg);
        vec2 dir = mag > 1e-4 ? (gAvg / mag) : biasDir;
        float speedBoost = clamp(mag / 0.85, 0.72, 1.32);
        imageStore(uFlFlowOut, tc, vec4(dir.x, dir.y, speedBoost, 0.0));
    }
    else
    {
        imageStore(uFlFlowOut, tc, vec4(biasDir.x, biasDir.y, 1.0, 0.0));
    }
}
