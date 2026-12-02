// Snow bimodal field, passes 1 and 2 (Weather.Esm): separable 1D bimodal Gaussian blur preserving sharp
// height discontinuities (roof tops vs beneath roofs, leaf canopy vs hill slope) without Chebyshev
// collapse or cutout aliasing.
#version 460 core
layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba32f, binding = 0) writeonly uniform image2D uOut;
layout(binding = 0) uniform sampler2D uSrc;
uniform ivec2 uSize;
uniform ivec2 uAxis;             // (stride, 0) horizontal then (0, stride) vertical
// x = invTwoSigma2 (in stepped texel units), y = integer radius R (2..12), z = bimodal gap threshold, w = unused
uniform vec4 uParams;

const float CX_SNOW_SKY_CUT = 0.9999;

void main()
{
    ivec2 t = ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(t, uSize))) return;

    int R = clamp(int(uParams.y + 0.5), 1, 12);
    float inv2s2 = uParams.x;
    float gap = uParams.z;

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

    if (wAny <= 1e-6)
    {
        imageStore(uOut, t, vec4(1.0, 1.0, 1.0, 0.0));
        return;
    }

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
        if (wSky <= 1e-6) imageStore(uOut, t, vec4(mean, mean, 1.0, 0.0));
        else imageStore(uOut, t, vec4(mean, 1.0, clamp(wSky / (wTop + wSky), 0.0, 1.0), 0.0));
        return;
    }

    float dTop = wTop > 1e-6 ? sTop / wTop : dmin;
    float dBot = wBotVal > 1e-6 ? sBot / wBotVal : (wSky > 1e-6 ? 1.0 : dmax);
    float fOpen = (wBotVal + wSky) / max(wTop + wBotVal + wSky, 1e-6);
    imageStore(uOut, t, vec4(dTop, dBot, clamp(fOpen, 0.0, 1.0), 0.0));
}
