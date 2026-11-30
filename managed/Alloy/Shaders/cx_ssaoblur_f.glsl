#version 460 core
in vec2 vUV;
out float frag;
layout(binding = 1) uniform sampler2D uSrc;      // the raw visibility
#include "cx_ssaolib.glsl"
// A rejected texel below this weight hands its place to a twin one pattern tile away.
const float CX_AO_TWIN_BELOW = 0.5;
const ivec2 CX_AO_TILE[4] = ivec2[4](ivec2(-4, 0), ivec2(4, 0), ivec2(0, -4), ivec2(0, 4));

// How much the texel at p counts for a pixel at view distance d0.
float CxBlurWeight(ivec2 p, vec2 inv, float d0, float invTol)
{
    float d = CxViewDist(textureLod(uDepth, (vec2(p) + 0.5) * inv, 0.0).r);
    return clamp(1.0 - abs(d - d0) * invTol, 0.0, 1.0);
}

void CxBlurAccum(ivec2 pix, ivec2 off, ivec2 sz, vec2 inv, float d0, float invTol, float w, float rawS, inout float sum, inout float wsum)
{
    if (w >= CX_AO_TWIN_BELOW) { sum += rawS * w; wsum += w; return; }
    ivec2 best = ivec2(-1);
    for (int i = 0; i < 4 && w < CX_AO_TWIN_BELOW; i++)
    {
        ivec2 twin = clamp(pix + off + CX_AO_TILE[i], ivec2(0), sz - 1);
        float tw = CxBlurWeight(twin, inv, d0, invTol);
        if (tw > w) { w = tw; best = twin; }
    }
    sum += (best.x >= 0 ? texelFetch(uSrc, best, 0).r : rawS) * w;
    wsum += w;
}

void main()
{
    float rawD0 = textureLod(uDepth, vUV, 0.0).r;
    if (rawD0 <= 0.0) { frag = 1.0; return; }
    ivec2 sz = textureSize(uSrc, 0);
    ivec2 pix = clamp(ivec2(vUV * vec2(sz)), ivec2(0), sz - 1);
    vec2 inv = 1.0 / vec2(sz);
    float d0 = CxViewDist(rawD0);
    float invTol = 1.0 / (0.05 * d0);
    float sum = 0.0, wsum = 0.0;
    if (textureSize(uDepth, 0) == sz)
    {
        for (int qy = -1; qy <= 1; qy += 2)
            for (int qx = -1; qx <= 1; qx += 2)
            {
                vec2 quv = (vec2(pix + ivec2(qx, qy)) + 1.0) * inv;
                vec4 dq = textureGather(uDepth, quv, 0);
                vec4 sq = textureGather(uSrc, quv, 0);
                vec4 wq = clamp(1.0 - abs(vec4(CxViewDist(dq.x), CxViewDist(dq.y), CxViewDist(dq.z), CxViewDist(dq.w)) - d0) * invTol, 0.0, 1.0);
                if (all(greaterThanEqual(wq, vec4(CX_AO_TWIN_BELOW))))
                {
                    sum += dot(sq, wq);
                    wsum += dot(wq, vec4(1.0));
                }
                else
                {
                    CxBlurAccum(pix, ivec2(qx,     qy + 1), sz, inv, d0, invTol, wq.x, sq.x, sum, wsum);
                    CxBlurAccum(pix, ivec2(qx + 1, qy + 1), sz, inv, d0, invTol, wq.y, sq.y, sum, wsum);
                    CxBlurAccum(pix, ivec2(qx + 1, qy    ), sz, inv, d0, invTol, wq.z, sq.z, sum, wsum);
                    CxBlurAccum(pix, ivec2(qx,     qy    ), sz, inv, d0, invTol, wq.w, sq.w, sum, wsum);
                }
            }
    }
    else
    {
        for (int y = -1; y <= 2; y++)
            for (int x = -1; x <= 2; x++)
            {
                ivec2 p = clamp(pix + ivec2(x, y), ivec2(0), sz - 1);
                float w = CxBlurWeight(p, inv, d0, invTol);
                // beside a silhouette the window loses part of the pattern: the same phase 4 texels on keeps all 16 in the sum
                for (int i = 0; i < 4 && w < CX_AO_TWIN_BELOW; i++)
                {
                    ivec2 twin = clamp(pix + ivec2(x, y) + CX_AO_TILE[i], ivec2(0), sz - 1);
                    float tw = CxBlurWeight(twin, inv, d0, invTol);
                    if (tw > w) { w = tw; p = twin; }
                }
                sum += texelFetch(uSrc, p, 0).r * w;
                wsum += w;
            }
    }
    frag = wsum > 0.0 ? sum / wsum : texelFetch(uSrc, pix, 0).r;
}
