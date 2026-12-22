//=============================================================================
// cx_se_gasview -- sky pass, every frame: the nebulae the camera sees
// (skyNebula, half the view's resolution): rgb its light, a what its dust
// hides (cx_se_wonders). The gas is soft, so half resolution holds all of it.
// Off, or by day, it costs a clear.
//=============================================================================
#include "cx_se_wonders.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyNebula;

const int STEPS = 20;

void main()
{
    ivec2 b = ivec2(gl_GlobalInvocationID.xy), size = imageSize(skyNebula);
    if (any(greaterThanEqual(b, size)))
        return;
    vec4 v = vec4(0.0);
    if (NEBULA + GALLEON + COLORSPRAY > 0.0)
    {
        vec3 dir = SkyPassDir((vec2(b) + 0.5) / vec2(size));
        float pix = length(SkyPassDir((vec2(b) + vec2(1.5, 0.5)) / vec2(size)) - dir);
        if (dir.z > -0.02)
            v = SkyGas(dir, pix, SKY_TIME, SkyConst(SKYC_FRAME).z, STEPS);
    }
    imageStore(skyNebula, b, v);
}
