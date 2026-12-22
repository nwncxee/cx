//=============================================================================
// cx_se_cloud -- sky pass, every frame: this frame's cloud marches for
// the main view (skyCloudFresh, a quarter of the resolution), and how far off
// each one's cloud is (skyCloudFar, km; 0 where it met none).
//
// One march per 2 x 2 block of the half-resolution view, at the texel whose
// turn it is (cx_se_cloudlib's CloudTurn), the start jittered a step along the
// golden-ratio sequence each time the turn comes round. cx_se_cloudr folds
// them into the view's clouds. Under more suns than one cx_se_cloudsun, this
// same march with their light in it, runs in its place.
//=============================================================================
#ifndef CLOUD_SUNS
#define CLOUD_SUNS 0
#endif
#include "cx_se_cloudlib.glsl"

layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform writeonly image2D skyCloudFresh;
layout(r16f) uniform writeonly image2D skyCloudFar;

const float AIM_SPREAD = 0.8;       // texels, across

void main()
{
    ivec2 b = ivec2(gl_GlobalInvocationID.xy);
    if (SunMoreAny() != (CLOUD_SUNS == 1) || any(greaterThanEqual(b, imageSize(skyCloudFresh))))
        return;
    // the half-resolution view's extent, as the host rounds a `view 2` image
    ivec2 hsize = (cxView + 1) / 2;
    int k;
    ivec2 px = min(CloudTurn(b, k), hsize - 1);
    CloudCost cost = CloudCostNow();
    int turn = (k >> 2) & 255;
    // a little about the texel's middle each time, so an edge settles smooth instead of stepped
    vec2 aim = (fract(vec2(0.7548777, 0.5698403) * float(turn) + 0.5) - 0.5) * AIM_SPREAD;
    vec3 dir = CloudViewDir((vec2(px) + 0.5 + aim) / vec2(hsize));
    vec4 res = vec4(0.0, 0.0, 0.0, 1.0);
    float far = 0.0;
    if (dir.z >= -0.05)
        res = CloudMarchFar(dir, fract(SkyIgn(vec2(px)) + float(turn) * 0.618034), cost.steps, cost.taps, far);
    imageStore(skyCloudFresh, b, res);
    imageStore(skyCloudFar, b, vec4(far));
}
