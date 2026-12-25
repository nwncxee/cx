//=============================================================================
// cx_se_pano -- sky pass, ahead of a probe capture: the clouds as a small panorama
// (skyPano: compass azimuth across, elevation -6..90 degrees up): what the
// environment-probe faces see. Fewer steps, no history.
//=============================================================================
#include "cx_se_cloudlib.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyPano;

void main()
{
    ivec2 px = ivec2(gl_GlobalInvocationID.xy), size = imageSize(skyPano);
    if (any(greaterThanEqual(px, size)))
        return;
    vec2 uv = (vec2(px) + 0.5) / vec2(size);
    vec3 dir = SkyPanoDir(uv);
    CloudCost cost = CloudCostNow();
    imageStore(skyPano, px, CloudMarch(dir, 0.5, cost.panoSteps, cost.panoTaps));
}
