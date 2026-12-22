//=============================================================================
// cx_se_noisefn -- tileable gradient and cellular noise for the sky
// engine's generators (cx_se_noise, cx_se_weather). Every lattice wraps
// at its period, so the images they fill tile with no seam.
//=============================================================================
#ifndef CX_SE_NOISEFN
#define CX_SE_NOISEFN

#include "cx_se_lib.glsl"

/// A lattice cell wrapped into 0..period-1. GLSL leaves % undefined for a negative operand (NVIDIA gets a cell of -1
/// wrong unless the period is a power of two), so the cell is lifted clear of zero first: callers pass p >= 0.
ivec3 NzWrap(ivec3 c, int period) { return (c + 64 * period) % period; }

/// Perlin gradient noise, periodic in `period` lattice cells; about -0.7..0.7.
float NzPerlin(vec3 p, int period)
{
    ivec3 i = ivec3(floor(p));
    vec3 f = fract(p);
    vec3 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    float n[8];
    for (int k = 0; k < 8; k++)
    {
        ivec3 o = ivec3(k & 1, (k >> 1) & 1, (k >> 2) & 1);
        vec3 g = normalize(SkyHash3(NzWrap(i + o, period)) * 2.0 - 1.0 + vec3(1e-4));
        n[k] = dot(g, f - vec3(o));
    }
    return mix(mix(mix(n[0], n[1], u.x), mix(n[2], n[3], u.x), u.y),
               mix(mix(n[4], n[5], u.x), mix(n[6], n[7], u.x), u.y), u.z);
}

/// Perlin fBm over `octaves`, each doubling frequency and period; mapped to 0..1.
float NzPerlinFbm(vec3 p, int period, int octaves)
{
    float sum = 0.0, amp = 0.5, norm = 0.0;
    for (int o = 0; o < octaves; o++)
    {
        sum += NzPerlin(p, period) * amp;
        norm += amp;
        p *= 2.0;
        period *= 2;
        amp *= 0.5;
    }
    return clamp(sum / norm * 0.85 + 0.5, 0.0, 1.0);
}

/// Worley F1 (distance to the nearest feature point), periodic; 0 at a point, ~1 between.
float NzWorley(vec3 p, int period)
{
    ivec3 i = ivec3(floor(p));
    vec3 f = fract(p);
    float d = 1e9;
    for (int z = -1; z <= 1; z++)
    for (int y = -1; y <= 1; y++)
    for (int x = -1; x <= 1; x++)
    {
        ivec3 o = ivec3(x, y, z);
        vec3 r = vec3(o) + SkyHash3(NzWrap(i + o, period) + ivec3(911, 0, 0)) - f;
        d = min(d, dot(r, r));
    }
    return sqrt(d);
}

/// Inverted Worley fBm from three Worley octaves already taken: bright billows, dark seams; 0..1.
float NzInvFbm(float a, float b, float c)
{
    return clamp(1.0 - (a * 0.625 + b * 0.25 + c * 0.125), 0.0, 1.0);
}

/// Inverted Worley fBm at `freq`, 2x and 4x: for a caller that needs just the one.
float NzWorleyFbm(vec3 p, int freq)
{
    return NzInvFbm(NzWorley(p * float(freq), freq), NzWorley(p * float(freq * 2), freq * 2),
                    NzWorley(p * float(freq * 4), freq * 4));
}

#endif
