//=============================================================================
// cx_se_gas -- sky pass, once: the nebulae's noise volume (skyGas, 128^3).
// The clouds' own noise is billows; gas in the void is combed, torn and
// threaded, so it has a volume of its own, stirred along a curl field:
//   r  soft masses (Perlin fBm, stretched over 0..1)
//   g  threads: ridges on ridges, thin and branching
//   b  a second, broader soft field: where hearts burn, which way colours lean
//   a  fine torn wisps
//=============================================================================
#include "cx_se_noisefn.glsl"

layout(local_size_x = 4, local_size_y = 4, local_size_z = 4) in;
layout(rgba8) uniform writeonly image3D skyGas;

/// A swirl without sources, periodic in `period` cells (cx_se_noise's NzCurl over a smoother step).
vec3 GasSwirl(vec3 p, int period)
{
    const float e = 0.15;
    vec3 q = p + 2.0;
    vec3 a = vec3(NzPerlin(q + vec3(0.0, e, 0.0), period) - NzPerlin(q - vec3(0.0, e, 0.0), period),
                  NzPerlin(q + vec3(0.0, 0.0, e), period) - NzPerlin(q - vec3(0.0, 0.0, e), period),
                  NzPerlin(q + vec3(e, 0.0, 0.0), period) - NzPerlin(q - vec3(e, 0.0, 0.0), period));
    vec3 r = q.zxy + 0.5 * float(period);
    vec3 b = vec3(NzPerlin(r + vec3(0.0, e, 0.0), period) - NzPerlin(r - vec3(0.0, e, 0.0), period),
                  NzPerlin(r + vec3(0.0, 0.0, e), period) - NzPerlin(r - vec3(0.0, 0.0, e), period),
                  NzPerlin(r + vec3(e, 0.0, 0.0), period) - NzPerlin(r - vec3(e, 0.0, 0.0), period));
    return (a - b.yzx) / (2.0 * e);
}

/// Ridges on ridges: each octave's crests stand only where the last one's did, so threads branch into finer threads.
float GasRidges(vec3 p, int period, int octaves)
{
    float sum = 0.0, amp = 0.5, norm = 0.0, on = 1.0;
    for (int i = 0; i < octaves; i++)
    {
        float r = 1.0 - min(abs(NzPerlin(p + 2.0, period)) * 1.9, 1.0);
        r *= r;
        sum += amp * r * on;
        norm += amp;
        on = clamp(r * 1.7, 0.0, 1.0);
        amp *= 0.6;
        p *= 2.0;
        period *= 2;
    }
    return sum / norm;
}

void main()
{
    ivec3 g = ivec3(gl_GlobalInvocationID), size = imageSize(skyGas);
    if (any(greaterThanEqual(g, size)))
        return;
    vec3 p = (vec3(g) + 0.5) / vec3(size);
    vec3 c = p + 1.0 + GasSwirl(p * 3.0, 3) * 0.05 + GasSwirl(p * 7.0, 7) * 0.016;
    float soft = NzPerlinFbm(c * 4.0, 4, 5);
    float hearts = NzPerlinFbm((p + 1.37) * 3.0, 3, 3);
    float threads = GasRidges(c * 5.0, 5, 4);
    float wisps = GasRidges(c * 9.0 + 0.5, 9, 3);
    imageStore(skyGas, g, vec4(clamp((soft - 0.5) * 1.9 + 0.5, 0.0, 1.0), clamp(threads * 1.25, 0.0, 1.0),
                               clamp((hearts - 0.5) * 2.0 + 0.5, 0.0, 1.0), clamp(wisps * 1.25, 0.0, 1.0)));
}
