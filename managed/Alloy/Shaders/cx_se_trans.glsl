//=============================================================================
// cx_se_trans -- sky pass: the transmittance LUT (skyTrans).
// One texel per (height, exit point): the air's optical depth from there to
// the top, at this frame's haze (SkyMieScale), so storms grey the horizon.
//=============================================================================
#define CX_SE_WRITING_TRANS
#include "cx_se_luts.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyTrans;

const int TRANS_STEPS = 40;

void main()
{
    ivec2 px = ivec2(gl_GlobalInvocationID.xy), size = imageSize(skyTrans);
    if (any(greaterThanEqual(px, size)))
        return;
    float r, mu;
    SkyTransRMu(SkyLutUv(px, size), r, mu);
    float t = max(SkyRaySphere(r, mu, SKY_RT), 0.0);
    float dt = t / float(TRANS_STEPS), mie = SkyMieScale();
    vec3 depth = vec3(0.0);
    for (int i = 0; i < TRANS_STEPS; i++)
    {
        float s = (float(i) + 0.5) * dt;
        float h = sqrt(r * r + s * s + 2.0 * r * mu * s) - SKY_RG;
        depth += SkyMediumAt(h, mie).ext * dt;
    }
    imageStore(skyTrans, px, vec4(exp(-depth), 1.0));
}
