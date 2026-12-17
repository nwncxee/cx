// Snow bimodal field, passes 1 and 2 (Weather.Esm): separable 1D bimodal Gaussian blur preserving sharp
// height discontinuities (roof tops vs beneath roofs, leaf canopy vs hill slope) without Chebyshev
// collapse or cutout aliasing.
#version 460 core
layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba32f, binding = 0) writeonly uniform image2D uOut;
layout(binding = 0) uniform sampler2D uSrc;
uniform ivec2 uSize;
uniform ivec2 uAxis;             // (stride, 0) horizontal then (0, stride) vertical
// x = invTwoSigma2 (in stepped texel units), y = integer radius R (2..12), z = bimodal gap threshold,
// w = 1 on the final pass to pack the conservative 2x2 open-ceiling depth into .w for 1-fetch open early-out.
uniform vec4 uParams;

const float CX_SNOW_SKY_CUT = 0.9999;

shared float sOpen[9][9];

/// Depth ceiling above which <c>CxSnowFieldEval(vec4(q, 0.0), ref, softZ)</c> is guaranteed >= 0.9999
/// (so <c>raw >= 0.99</c> returns full open snow) for every <c>ref <= ceiling - softZ</c>.
float CxSnowOpenCeiling(vec3 q)
{
    return q.z >= CX_SNOW_SKY_CUT ? q.y : min(q.x, q.y);
}

vec3 CxSnowBlurAt(ivec2 t, int R, float inv2s2, float gap)
{
    float dmin = 1.0, dmax = 0.0, wAny = 0.0;
    for (int k = -R; k <= R; k++)
    {
        float wk = exp(-float(k * k) * inv2s2);
        ivec2 p = clamp(t + uAxis * k, ivec2(0), uSize - 1);
        vec3 q = texelFetch(uSrc, p, 0).xyz;
        float wt = (1.0 - q.z) * wk;
        float wb = q.z * wk;
        if (wt > 1e-6 && q.x < CX_SNOW_SKY_CUT) { dmin = min(dmin, q.x); dmax = max(dmax, q.x); wAny += wt; }
        if (wb > 1e-6 && q.y < CX_SNOW_SKY_CUT) { dmin = min(dmin, q.y); dmax = max(dmax, q.y); wAny += wb; }
    }

    if (wAny <= 1e-6) return vec3(1.0);

    bool bimodal = (dmax - dmin) > gap;
    float dsplit = 0.5 * (dmin + dmax);

    float sTop = 0.0, wTop = 0.0;
    float sBot = 0.0, wBotVal = 0.0;
    float wSky = 0.0;

    for (int k = -R; k <= R; k++)
    {
        float wk = exp(-float(k * k) * inv2s2);
        ivec2 p = clamp(t + uAxis * k, ivec2(0), uSize - 1);
        vec3 q = texelFetch(uSrc, p, 0).xyz;
        float wt = (1.0 - q.z) * wk;
        float wb = q.z * wk;

        if (wt > 1e-6)
        {
            if (q.x >= CX_SNOW_SKY_CUT) wSky += wt;
            else if (!bimodal || q.x < dsplit) { sTop += q.x * wt; wTop += wt; }
            else { sBot += q.x * wt; wBotVal += wt; }
        }
        if (wb > 1e-6)
        {
            if (q.y >= CX_SNOW_SKY_CUT) wSky += wb;
            else if (!bimodal || q.y < dsplit) { sTop += q.y * wb; wTop += wb; }
            else { sBot += q.y * wb; wBotVal += wb; }
        }
    }

    if (!bimodal)
    {
        float mean = sTop / max(wTop, 1e-6);
        if (wSky <= 1e-6) return vec3(mean, mean, 1.0);
        return vec3(mean, 1.0, clamp(wSky / (wTop + wSky), 0.0, 1.0));
    }

    float dTop = wTop > 1e-6 ? sTop / wTop : dmin;
    float dBot = wBotVal > 1e-6 ? sBot / wBotVal : (wSky > 1e-6 ? 1.0 : dmax);
    float fOpen = (wBotVal + wSky) / max(wTop + wBotVal + wSky, 1e-6);
    return vec3(dTop, dBot, clamp(fOpen, 0.0, 1.0));
}

void main()
{
    ivec2 t = ivec2(gl_GlobalInvocationID.xy);
    bool inBounds = all(lessThan(t, uSize));
    int R = clamp(int(uParams.y + 0.5), 1, 12);
    float inv2s2 = uParams.x;
    float gap = uParams.z;

    if (uParams.w > 0.5)
    {
        uvec2 l = gl_LocalInvocationID.xy;
        ivec2 wgBase = ivec2(gl_WorkGroupID.xy) * 8;
        ivec2 maxC = max(uSize - 1, ivec2(0));
        vec3 res = CxSnowBlurAt(min(t, maxC), R, inv2s2, gap);
        sOpen[l.y][l.x] = CxSnowOpenCeiling(res);
        if (l.x == 0u)
        {
            ivec2 tc = min(wgBase + ivec2(8, int(l.y)), maxC);
            sOpen[l.y][8] = CxSnowOpenCeiling(CxSnowBlurAt(tc, R, inv2s2, gap));
        }
        if (l.y == 0u)
        {
            ivec2 tc = min(wgBase + ivec2(int(l.x), 8), maxC);
            sOpen[8][l.x] = CxSnowOpenCeiling(CxSnowBlurAt(tc, R, inv2s2, gap));
        }
        if (l.x == 0u && l.y == 0u)
        {
            ivec2 tc = min(wgBase + ivec2(8, 8), maxC);
            sOpen[8][8] = CxSnowOpenCeiling(CxSnowBlurAt(tc, R, inv2s2, gap));
        }
        memoryBarrierShared();
        barrier();
        if (inBounds)
        {
            float wMin = min(min(sOpen[l.y][l.x], sOpen[l.y][l.x + 1u]),
                             min(sOpen[l.y + 1u][l.x], sOpen[l.y + 1u][l.x + 1u]));
            imageStore(uOut, t, vec4(res, wMin));
        }
        return;
    }

    if (!inBounds) return;
    imageStore(uOut, t, vec4(CxSnowBlurAt(t, R, inv2s2, gap), 0.0));
}
